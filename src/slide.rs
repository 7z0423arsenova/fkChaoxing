//! 滑块验证码缺口识别：纯算法实现 ddddocr 的 `slide_match`。
//!
//! 对应 ddddocr 1.6.1 `core/slide_engine.py` 的 `_edge_based_match`：
//! 灰度 → Canny 边缘检测 → 归一化互相关模板匹配（TM_CCOEFF_NORMED），
//! 返回滑块在背景图中的中心坐标。不依赖 ONNX 模型，也不依赖 OpenCV。

#![allow(dead_code)]

use anyhow::{Result, bail};
use image::{DynamicImage, GrayImage, Luma};

/// 缺口识别结果。
#[derive(Debug, Clone, Copy)]
pub struct SlideMatch {
    /// 缺口中心的 x 坐标。
    pub target_x: u32,
    /// 缺口中心的 y 坐标。
    pub target_y: u32,
    /// 匹配置信度（归一化互相关系数）。
    pub confidence: f64,
}

/// 识别滑块缺口位置。
///
/// `target` 是滑块小图，`background` 是带缺口的背景大图。
pub fn slide_match(target: &[u8], background: &[u8]) -> Result<SlideMatch> {
    let target_gray = load_gray(target)?;
    let background_gray = load_gray(background)?;
    edge_based_match(&target_gray, &background_gray)
}

fn load_gray(bytes: &[u8]) -> Result<GrayImage> {
    let img =
        image::load_from_memory(bytes).map_err(|error| anyhow::anyhow!("图片解码失败：{error}"))?;
    let gray = match img {
        DynamicImage::ImageLuma8(g) => g,
        other => other.to_luma8(),
    };
    if gray.width() == 0 || gray.height() == 0 {
        bail!("图片为空");
    }
    Ok(gray)
}

/// 参考 ddddocr 的 `_edge_based_match`：Canny 边缘 + 归一化互相关。
fn edge_based_match(target: &GrayImage, background: &GrayImage) -> Result<SlideMatch> {
    if target.width() > background.width() || target.height() > background.height() {
        bail!("滑块图不能大于背景图");
    }
    let target_edges = canny(target, 50.0, 150.0);
    let background_edges = canny(background, 50.0, 150.0);

    let (max_x, max_y, confidence) = match_template_ncc(&background_edges, &target_edges);
    Ok(SlideMatch {
        target_x: max_x + target.width() / 2,
        target_y: max_y + target.height() / 2,
        confidence,
    })
}

/// Canny 边缘检测（简化但足够用于滑块匹配）。
fn canny(img: &GrayImage, low: f32, high: f32) -> GrayImage {
    let (w, h) = (img.width() as i64, img.height() as i64);
    // 先做一次 3x3 均值模糊降噪。
    let blurred = blur3(img);
    let mut mag = vec![0f32; (w * h) as usize];
    let mut max_mag = 0f32;
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let gx = sobel_x(&blurred, x, y);
            let gy = sobel_y(&blurred, x, y);
            let m = (gx * gx + gy * gy).sqrt();
            mag[(y * w + x) as usize] = m;
            if m > max_mag {
                max_mag = m;
            }
        }
    }
    let mut out = GrayImage::new(w as u32, h as u32);
    for y in 0..h {
        for x in 0..w {
            let m = mag[(y * w + x) as usize];
            // 双阈值 + 简单滞后：高阈值直接保留，低阈值需邻域有边缘。
            let strong = m >= high;
            let weak = m >= low;
            let keep = if strong {
                true
            } else if weak {
                has_strong_neighbor(&mag, w, h, x, y, high)
            } else {
                false
            };
            if keep {
                out.put_pixel(x as u32, y as u32, Luma([255u8]));
            }
        }
    }
    out
}

fn blur3(img: &GrayImage) -> GrayImage {
    let (w, h) = (img.width() as i64, img.height() as i64);
    let mut out = GrayImage::new(w as u32, h as u32);
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let mut sum = 0u32;
            for dy in -1..=1 {
                for dx in -1..=1 {
                    sum += img.get_pixel((x + dx) as u32, (y + dy) as u32)[0] as u32;
                }
            }
            out.put_pixel(x as u32, y as u32, Luma([(sum / 9) as u8]));
        }
    }
    out
}

fn sobel_x(img: &GrayImage, x: i64, y: i64) -> f32 {
    let get = |dx: i64, dy: i64| img.get_pixel((x + dx) as u32, (y + dy) as u32)[0] as f32;
    -get(-1, -1) - 2.0 * get(-1, 0) - get(-1, 1) + get(1, -1) + 2.0 * get(1, 0) + get(1, 1)
}

fn sobel_y(img: &GrayImage, x: i64, y: i64) -> f32 {
    let get = |dx: i64, dy: i64| img.get_pixel((x + dx) as u32, (y + dy) as u32)[0] as f32;
    -get(-1, -1) - 2.0 * get(0, -1) - get(1, -1) + get(-1, 1) + 2.0 * get(0, 1) + get(1, 1)
}

fn has_strong_neighbor(mag: &[f32], w: i64, h: i64, x: i64, y: i64, high: f32) -> bool {
    for dy in -1..=1 {
        for dx in -1..=1 {
            let (nx, ny) = (x + dx, y + dy);
            if nx < 0 || ny < 0 || nx >= w || ny >= h {
                continue;
            }
            if mag[(ny * w + nx) as usize] >= high {
                return true;
            }
        }
    }
    false
}

/// 归一化互相关模板匹配（对应 OpenCV 的 TM_CCOEFF_NORMED）。
///
/// 返回背景图中匹配得分最高的左上角坐标与相关系数。
fn match_template_ncc(background: &GrayImage, target: &GrayImage) -> (u32, u32, f64) {
    let (bw, bh) = (background.width(), background.height());
    let (tw, th) = (target.width(), target.height());
    if bw < tw || bh < th {
        return (0, 0, 0.0);
    }

    // 目标图的均值与去均值数组。
    let t_mean = mean(target);
    let t_denom = variance_denom(target, t_mean);

    let mut best_x = 0u32;
    let mut best_y = 0u32;
    let mut best_score = f64::NEG_INFINITY;

    for y in 0..=(bh - th) {
        for x in 0..=(bw - tw) {
            // 背景窗口的均值。
            let b_mean = window_mean(background, x, y, tw, th);
            let mut num = 0.0;
            let mut b_denom = 0.0;
            for ty in 0..th {
                for tx in 0..tw {
                    let t = target.get_pixel(tx, ty)[0] as f64 - t_mean;
                    let b = background.get_pixel(x + tx, y + ty)[0] as f64 - b_mean;
                    num += t * b;
                    b_denom += b * b;
                }
            }
            let denom = (t_denom * b_denom).sqrt();
            let score = if denom > 1e-9 { num / denom } else { 0.0 };
            if score > best_score {
                best_score = score;
                best_x = x;
                best_y = y;
            }
        }
    }
    (best_x, best_y, best_score)
}

fn mean(img: &GrayImage) -> f64 {
    let mut sum = 0f64;
    for p in img.pixels() {
        sum += p[0] as f64;
    }
    sum / (img.width() as f64 * img.height() as f64)
}

fn variance_denom(img: &GrayImage, mean: f64) -> f64 {
    let mut sum = 0f64;
    for p in img.pixels() {
        let d = p[0] as f64 - mean;
        sum += d * d;
    }
    sum
}

fn window_mean(img: &GrayImage, x: u32, y: u32, w: u32, h: u32) -> f64 {
    let mut sum = 0f64;
    for ty in 0..h {
        for tx in 0..w {
            sum += img.get_pixel(x + tx, y + ty)[0] as f64;
        }
    }
    sum / (w as f64 * h as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn textured(w: u32, h: u32, base: u8) -> GrayImage {
        let mut img = GrayImage::new(w, h);
        for y in 0..h {
            for x in 0..w {
                let v = ((x * 7 + y * 13) % 50) as u8;
                img.put_pixel(x, y, Luma([base + v]));
            }
        }
        img
    }

    fn encode(img: &GrayImage) -> Vec<u8> {
        let mut bytes = Vec::new();
        img.write_to(
            &mut std::io::Cursor::new(&mut bytes),
            image::ImageFormat::Png,
        )
        .unwrap();
        bytes
    }

    /// 背景上有一个独特纹理块（缺口），滑块图就是该纹理块，验证能定位。
    #[test]
    fn matches_a_synthetic_gap() {
        let bg_w = 200u32;
        let bg_h = 80u32;
        // 背景统一纹理。
        let mut bg = textured(bg_w, bg_h, 150);
        let (gap_x, gap_y, gw, gh) = (120u32, 30u32, 24u32, 16u32);
        // 缺口位置放一个独特纹理块（与周围不同）。
        let mut target = GrayImage::new(gw, gh);
        for y in 0..gh {
            for x in 0..gw {
                let v = (((gap_x + x) * 3 + (gap_y + y) * 5) % 60 + 30) as u8;
                bg.put_pixel(gap_x + x, gap_y + y, Luma([v]));
                target.put_pixel(x, y, Luma([v]));
            }
        }

        let result = slide_match(&encode(&target), &encode(&bg)).unwrap();
        let expect_x = gap_x + gw / 2;
        let expect_y = gap_y + gh / 2;
        assert!(
            (result.target_x as i64 - expect_x as i64).abs() <= 4,
            "x={} expect={}",
            result.target_x,
            expect_x
        );
        assert!(
            (result.target_y as i64 - expect_y as i64).abs() <= 4,
            "y={} expect={}",
            result.target_y,
            expect_y
        );
        assert!(result.confidence > 0.3, "confidence={}", result.confidence);
    }
}
