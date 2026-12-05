//! 内置验证码识别：用 tract 运行 ddddocr 的 ONNX 模型。
//!
//! 学习通的反爬验证码是简单的图片字符验证码。之前通过 Python 子进程调用
//! ddddocr，需要用户自己 `pip install`。这里把 ddddocr 的 `common_old.onnx`
//! 和字符集直接编进二进制，用纯 Rust 的 tract 推理，运行时不依赖 Python、
//! ddddocr、onnxruntime 或 OpenCV。
//!
//! 模型来源、转换方式和许可证见 `resource/ddddocr/README.md`。

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use image::imageops::FilterType;
use image::{DynamicImage, GrayImage, Luma};
use tokio::sync::OnceCell;
use tracing::debug;
use tract_onnx::prelude::*;

/// 模型在编译时嵌入，安装后不需要额外的模型文件。
const MODEL: &[u8] = include_bytes!("../resource/ddddocr/common_old.onnx");
/// ddddocr 的字符集（`CHARSET_OLD`），索引与模型输出对齐。
const CHARSET_JSON: &str = include_str!("../resource/ddddocr/charset.json");

/// 模型输入高度固定为 64，宽度按原图比例缩放。
const INPUT_HEIGHT: u32 = 64;
/// 与 ddddocr 常驻进程一致的二值化阈值。
const THRESHOLD: u8 = 190;

/// 可替换的 OCR 后端；测试里可以注入假实现，避免真的跑模型。
pub trait OcrBackend: Send + Sync {
    fn recognize<'a>(
        &'a self,
        image: &'a [u8],
    ) -> Pin<Box<dyn Future<Output = Result<String>> + Send + 'a>>;
}

/// 使用内置 ONNX 模型的 OCR 后端。
pub struct NativeOcr {
    /// 单次识别的超时时间。
    timeout: Duration,
    /// 模型按需加载：只有真正遇到验证码时才会花时间解析模型。
    engine: OnceCell<Arc<Engine>>,
}

impl NativeOcr {
    pub fn new(timeout: Duration) -> Self {
        Self {
            timeout,
            engine: OnceCell::new(),
        }
    }

    async fn engine(&self) -> Result<&Arc<Engine>> {
        self.engine
            .get_or_try_init(|| async {
                let engine = tokio::task::spawn_blocking(Engine::load)
                    .await
                    .context("内置 OCR 模型加载线程异常")?
                    .context("加载内置 OCR 模型失败")?;
                Ok::<_, anyhow::Error>(Arc::new(engine))
            })
            .await
    }

    async fn classify(&self, image: &[u8]) -> Result<String> {
        let engine = self.engine().await?.clone();
        let image = image.to_vec();
        tokio::time::timeout(
            self.timeout,
            tokio::task::spawn_blocking(move || engine.recognize(&image)),
        )
        .await
        .context("等待内置 OCR 识别超时")?
        .context("内置 OCR 识别线程异常")?
    }
}

impl OcrBackend for NativeOcr {
    fn recognize<'a>(
        &'a self,
        image: &'a [u8],
    ) -> Pin<Box<dyn Future<Output = Result<String>> + Send + 'a>> {
        Box::pin(self.classify(image))
    }
}

/// 加载好的模型和按输入宽度缓存的推理计划。
struct Engine {
    /// 解析后的模型；每次按具体宽度编译时克隆一份再优化。
    base: InferenceModel,
    charset: Vec<String>,
    /// 同一张验证码的宽度通常固定，按宽度缓存优化后的模型。
    compiled: Mutex<HashMap<u32, Arc<TypedRunnableModel<TypedModel>>>>,
}

impl Engine {
    fn load() -> Result<Self> {
        let started = std::time::Instant::now();
        let mut reader = std::io::Cursor::new(MODEL);
        let base = tract_onnx::onnx()
            .model_for_read(&mut reader)
            .context("解析内置 OCR 模型失败")?;
        let charset: Vec<String> =
            serde_json::from_str(CHARSET_JSON).context("解析内置 OCR 字符集失败")?;
        if charset.is_empty() {
            bail!("内置 OCR 字符集为空");
        }
        debug!(
            "内置 OCR 模型已加载：{} 个字符，耗时 {:?}",
            charset.len(),
            started.elapsed()
        );
        Ok(Self {
            base,
            charset,
            compiled: Mutex::new(HashMap::new()),
        })
    }

    /// 识别一张图片。先按学习通验证码做二值化/反色/膨胀，失败时回退为原图。
    fn recognize(&self, image: &[u8]) -> Result<String> {
        let image = image::load_from_memory(image).context("解码验证码图片失败")?;
        let gray = to_gray(&image);
        if gray.width() == 0 || gray.height() == 0 {
            bail!("验证码图片尺寸为空");
        }

        let code = self.run(&worker_preprocess(&gray))?;
        if !code.is_empty() {
            return Ok(code);
        }
        self.run(&gray)
    }

    fn run(&self, gray: &GrayImage) -> Result<String> {
        let width = (u64::from(gray.width()) * u64::from(INPUT_HEIGHT)
            / u64::from(gray.height().max(1)))
        .max(1) as u32;
        let resized = image::imageops::resize(gray, width, INPUT_HEIGHT, FilterType::Lanczos3);
        let data: Vec<f32> = resized
            .pixels()
            .map(|pixel| f32::from(pixel[0]) / 255.0)
            .collect();
        let input = tract_ndarray::Array4::from_shape_vec(
            (1, 1, INPUT_HEIGHT as usize, width as usize),
            data,
        )
        .context("构造 OCR 输入张量失败")?;

        let plan = self.plan(width)?;
        let outputs = plan
            .run(tvec!(input.into_tensor().into()))
            .context("运行内置 OCR 模型失败")?;
        let output = outputs.first().context("内置 OCR 模型没有输出")?;
        self.decode(output)
    }

    fn plan(&self, width: u32) -> Result<Arc<TypedRunnableModel<TypedModel>>> {
        let compiled = self
            .compiled
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if let Some(plan) = compiled.get(&width) {
            return Ok(plan.clone());
        }
        drop(compiled);

        let plan = Arc::new(
            self.base
                .clone()
                .with_input_fact(
                    0,
                    f32::fact([1, 1, INPUT_HEIGHT as usize, width as usize]).into(),
                )
                .context("设置 OCR 输入形状失败")?
                .into_optimized()
                .context("优化 OCR 模型失败")?
                .into_runnable()
                .context("编译 OCR 模型失败")?,
        );
        self.compiled
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .insert(width, plan.clone());
        Ok(plan)
    }

    fn decode(&self, output: &Tensor) -> Result<String> {
        let view = output.to_array_view::<f32>().context("读取 OCR 输出失败")?;
        let shape = view.shape();
        let (steps, classes, layout) = match shape {
            [steps, 1, classes] => (*steps, *classes, Layout::StepsFirst),
            [1, steps, classes] => (*steps, *classes, Layout::BatchFirst),
            [1, classes] => (1, *classes, Layout::SingleRow),
            other => bail!("无法识别的 OCR 输出形状：{other:?}"),
        };

        let mut code = String::new();
        let mut previous = usize::MAX;
        for step in 0..steps {
            let mut best = 0;
            let mut best_value = f32::NEG_INFINITY;
            for class in 0..classes {
                let value = match layout {
                    Layout::StepsFirst => view[[step, 0, class]],
                    Layout::BatchFirst => view[[0, step, class]],
                    Layout::SingleRow => view[[0, class]],
                };
                if value > best_value {
                    best_value = value;
                    best = class;
                }
            }
            // CTC 解码：去掉连续重复和 blank（索引 0）。
            if best != previous && best != 0 {
                if let Some(character) = self.charset.get(best) {
                    code.push_str(character);
                }
            }
            previous = best;
        }
        Ok(normalize_code(&code))
    }
}

#[derive(Clone, Copy)]
enum Layout {
    StepsFirst,
    BatchFirst,
    SingleRow,
}

/// 把图片转成灰度。学习通验证码主要来自 cv2/Pillow，这里沿用 BT.601 系数。
fn to_gray(image: &DynamicImage) -> GrayImage {
    match image {
        DynamicImage::ImageLuma8(gray) => gray.clone(),
        DynamicImage::ImageLumaA8(gray) => {
            GrayImage::from_fn(gray.width(), gray.height(), |x, y| {
                Luma([gray.get_pixel(x, y)[0]])
            })
        }
        other => {
            let rgb = other.to_rgb8();
            GrayImage::from_fn(rgb.width(), rgb.height(), |x, y| {
                let pixel = rgb.get_pixel(x, y);
                let luma = (299 * u32::from(pixel[0])
                    + 587 * u32::from(pixel[1])
                    + 114 * u32::from(pixel[2])
                    + 500)
                    / 1000;
                Luma([luma as u8])
            })
        }
    }
}

/// 复刻 ddddocr 常驻进程里的 OpenCV 预处理：
/// 灰度阈值 190、反色，再用 3×2 的核膨胀，让笔画更连贯。
fn worker_preprocess(gray: &GrayImage) -> GrayImage {
    let (width, height) = gray.dimensions();
    let mut output = GrayImage::new(width, height);
    for y in 0..height {
        for x in 0..width {
            let mut max = 0u8;
            // cv2.dilate 的核是 np.ones([3, 2])（3 行 2 列），默认锚点在 (1, 1)。
            for dy in -1i32..=1 {
                for dx in -1i32..=0 {
                    let sx = x as i32 + dx;
                    let sy = y as i32 + dy;
                    if sx < 0 || sy < 0 || sx >= width as i32 || sy >= height as i32 {
                        continue;
                    }
                    let value = gray.get_pixel(sx as u32, sy as u32)[0];
                    let binary = if value > THRESHOLD { 255 } else { 0 };
                    max = max.max(255 - binary);
                }
            }
            output.put_pixel(x, y, Luma([max]));
        }
    }
    output
}

/// 只保留验证码里可能出现的 ASCII 字母和数字。
fn normalize_code(raw: &str) -> String {
    raw.chars().filter(|c| c.is_ascii_alphanumeric()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine as _;
    use base64::engine::general_purpose::STANDARD;

    #[test]
    fn normalizes_ocr_text() {
        assert_eq!(normalize_code(" aB3-9 \n"), "aB39");
        assert_eq!(normalize_code("你好"), "");
    }

    #[test]
    fn preprocess_binarizes_inverts_and_dilates() {
        let gray = GrayImage::from_raw(3, 1, vec![255, 0, 255]).unwrap();
        let output = worker_preprocess(&gray);
        // 白色背景变黑，黑色字符变白；3×2 的核把中间的白点向右扩一列。
        assert_eq!(output.get_pixel(0, 0)[0], 0);
        assert_eq!(output.get_pixel(1, 0)[0], 255);
        assert_eq!(output.get_pixel(2, 0)[0], 255);
    }

    #[test]
    fn preprocess_keeps_threshold_strict() {
        let gray = GrayImage::from_raw(1, 1, vec![THRESHOLD]).unwrap();
        assert_eq!(worker_preprocess(&gray).get_pixel(0, 0)[0], 255);
        let gray = GrayImage::from_raw(1, 1, vec![THRESHOLD + 1]).unwrap();
        assert_eq!(worker_preprocess(&gray).get_pixel(0, 0)[0], 0);
    }

    #[test]
    fn rejects_invalid_image() {
        let ocr = Engine::load().unwrap();
        assert!(ocr.recognize(b"not an image").is_err());
    }

    /// 真实跑一次内置模型。CI 默认执行，确保模型和 tract 版本仍然兼容。
    #[tokio::test]
    async fn recognizes_embedded_captcha() {
        let ocr = NativeOcr::new(Duration::from_secs(60));
        let image = STANDARD.decode(TEST_CAPTCHA_PNG).unwrap();
        let code = ocr
            .recognize(&image)
            .await
            .expect("内置 OCR 应该能识别测试验证码");
        assert_eq!(code, "a7b9");
    }

    /// 手动跑一批图片并打印结果（开发时对比 ddddocr 用）：
    /// `OCR_BATCH_DIR=/path cargo test ocr::tests::batch_manual -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn batch_manual() {
        let Ok(dir) = std::env::var("OCR_BATCH_DIR") else {
            return;
        };
        let engine = Engine::load().unwrap();
        let mut names: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|entry| {
                let path = entry.ok()?.path();
                let name = path.file_name()?.to_str()?.to_owned();
                name.starts_with("batch_").then_some((name, path))
            })
            .collect();
        names.sort();
        for (name, path) in names {
            let bytes = std::fs::read(path).unwrap();
            match engine.recognize(&bytes) {
                Ok(code) => println!("{name}\t{code}"),
                Err(error) => println!("{name}\tERROR {error:#}"),
            }
        }
    }

    /// 一张用 PIL 生成的 `a7B9` 验证码，模型实际识别为 `a7b9`。
    const TEST_CAPTCHA_PNG: &str = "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";
}
