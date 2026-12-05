# 内置验证码识别模型

本目录是可选验证码识别用到的模型和字符集。它们由 `src/ocr.rs` 在编译时
嵌入二进制，运行时不需要任何额外文件，也不需要 Python、ddddocr 或
onnxruntime。

## 文件

- `common_old.onnx`：ddddocr 1.6.1 的 `common_old.onnx`，把
  `com.microsoft.DynamicQuantizeLSTM` 换成了标准 ONNX LSTM，int8 权重改用
  `DequantizeLinear` 在运行时还原。
- `charset.json`：ddddocr 的 `CHARSET_OLD` 字符集，共 8210 项，索引与模型输出
  对齐。
- `LICENSE`：ddddocr 的 MIT 许可证。
- `convert_model.py`：重新生成 `common_old.onnx` 和 `charset.json` 的脚本，只在
  开发时需要 Python、onnx 和 numpy。

## 来源

- 项目：[sml2h3/ddddocr](https://github.com/sml2h3/ddddocr)（MIT）
- 版本：1.6.1（PyPI `ddddocr-1.6.1-py3-none-any.whl`）
- wheel 的 sha256：`c7c70f4ae2d0335440ae8b272eea48c9f6888ecef46785fe2311f0c97a133935`
- 原始 `common_old.onnx` 的 sha256：`b8f2ad9cbc1f2e3922a6cb9459e30824e7e2467f3fb4fd61420640e34ea0bf68`
- 转换后 `common_old.onnx` 的 sha256：`379480989776139f2cc37635ea1b5f5fcffb87d9c14010e8ee90c2a3be6dc953`

ddddocr 默认使用 `common_old.onnx` 和 `CHARSET_OLD`；1.6.1 的 `common.onnx`
是另一个更大的 beta 模型，本目录没有使用。

## 重新生成

```sh
python3 -m pip install onnx numpy
python3 resource/ddddocr/convert_model.py ddddocr-1.6.1-py3-none-any.whl resource/ddddocr
```

脚本会从 wheel 中导出模型、字符集和许可证，打印转换后模型的 sha256。
转换后的数值与 ONNX Runtime 的运行结果只有量化误差；`src/ocr.rs` 里的
`recognizes_embedded_captcha` 测试会用固定验证码检查模型仍能正确解码。
