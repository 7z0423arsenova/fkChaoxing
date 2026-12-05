#!/usr/bin/env python3
"""把 ddddocr 的量化模型转换成 tract 能直接运行的形式。

只在重新生成 resource/ddddocr/ 里的模型时需要运行，程序本身不依赖 Python。
用法：

    python3 -m pip install onnx numpy
    python3 resource/ddddocr/convert_model.py ddddocr-1.6.1-py3-none-any.whl resource/ddddocr

转换内容：
- 把 com.microsoft.DynamicQuantizeLSTM 换成标准 ONNX LSTM；
- int8 权重在运行时用 DequantizeLinear 还原，避免把权重展开成 float32；
- 从 wheel 里导出默认字符集 CHARSET_OLD 和 MIT 许可证。

模型来自 https://github.com/sml2h3/ddddocr（MIT）。ddddocr 1.6.1 默认
使用 wheel 里的 common_old.onnx 和 charsets.py 中的 CHARSET_OLD。
"""

import ast
import hashlib
import json
import sys
import zipfile
from pathlib import Path

import numpy as np
import onnx
from onnx import helper, numpy_helper


def extract(wheel: Path, out_dir: Path) -> Path:
    with zipfile.ZipFile(wheel) as archive:
        names = archive.namelist()
        model_name = next(name for name in names if name.endswith("/common_old.onnx"))
        charset_name = next(name for name in names if name.endswith("/charsets.py"))
        license_name = next(
            name for name in names
            if name.endswith("/licenses/LICENSE") and "dist-info" in name
        )
        raw_model = out_dir / "common_old.original.onnx"
        raw_model.write_bytes(archive.read(model_name))
        (out_dir / "charset.json").write_text(
            json.dumps(
                parse_charset(archive.read(charset_name)),
                ensure_ascii=False,
                separators=(",", ":"),
            ),
            encoding="utf-8",
        )
        (out_dir / "LICENSE").write_bytes(archive.read(license_name))
    return raw_model


def parse_charset(source: bytes) -> list[str]:
    tree = ast.parse(source.decode("utf-8"))
    for node in tree.body:
        if isinstance(node, ast.Assign) and getattr(node.targets[0], "id", "") == "CHARSET_OLD":
            return ast.literal_eval(node.value)
    raise SystemExit("charsets.py 里没有找到 CHARSET_OLD")


def convert(source: Path, target: Path) -> None:
    model = onnx.load(source)
    graph = model.graph
    initializers = {initializer.name: initializer for initializer in graph.initializer}
    array = lambda name: numpy_helper.to_array(initializers[name])

    def constant_int64(name: str, values: list[int]) -> str:
        graph.initializer.append(
            numpy_helper.from_array(np.array(values, dtype=np.int64), name)
        )
        return name

    def constant_f32(name: str, value: float) -> str:
        graph.initializer.append(
            numpy_helper.from_array(np.array(value, dtype=np.float32), name)
        )
        return name

    def constant_i8(name: str, value: int) -> str:
        graph.initializer.append(
            numpy_helper.from_array(np.array(value, dtype=np.int8), name)
        )
        return name

    nodes = []
    dropped = set()
    for node in graph.node:
        if node.op_type != "DynamicQuantizeLSTM":
            nodes.append(node)
            continue
        attributes = {
            attribute.name: helper.get_attribute_value(attribute)
            for attribute in node.attribute
        }
        weights = array(node.input[1])
        recurrent = array(node.input[2])
        weight_scale, weight_zero = array(node.input[8]), array(node.input[9])
        recurrent_scale, recurrent_zero = array(node.input[10]), array(node.input[11])
        assert weight_scale.shape == (2,) and recurrent_scale.shape == (2,)

        # 原始权重的布局是 [dirs, hidden, 4*hidden]，标准 LSTM 要 [dirs, 4*hidden, hidden]。
        weights = np.ascontiguousarray(np.transpose(weights, (0, 2, 1)))
        recurrent = np.ascontiguousarray(np.transpose(recurrent, (0, 2, 1)))
        weight_name = node.input[1] + "_transposed"
        recurrent_name = node.input[2] + "_transposed"
        graph.initializer.append(numpy_helper.from_array(weights, weight_name))
        graph.initializer.append(numpy_helper.from_array(recurrent, recurrent_name))
        for name in node.input[1:3] + node.input[8:12]:
            dropped.add(name)

        def dequantize(source_name: str, scale, zero, prefix: str) -> str:
            parts = []
            for direction in range(weights.shape[0]):
                scale_name = constant_f32(f"{prefix}_scale_{direction}", float(scale[direction]))
                zero_name = constant_i8(f"{prefix}_zero_{direction}", int(zero[direction]))
                starts = constant_int64(f"{prefix}_starts_{direction}", [direction])
                ends = constant_int64(f"{prefix}_ends_{direction}", [direction + 1])
                axes = constant_int64(f"{prefix}_axes_{direction}", [0])
                nodes.append(
                    helper.make_node(
                        "Slice",
                        [source_name, starts, ends, axes],
                        [f"{prefix}_slice_{direction}"],
                        name=f"{prefix}_slice_{direction}",
                    )
                )
                nodes.append(
                    helper.make_node(
                        "DequantizeLinear",
                        [f"{prefix}_slice_{direction}", scale_name, zero_name],
                        [f"{prefix}_float_{direction}"],
                        name=f"{prefix}_float_{direction}",
                    )
                )
                parts.append(f"{prefix}_float_{direction}")
            nodes.append(
                helper.make_node(
                    "Concat", parts, [f"{prefix}_float"], axis=0, name=f"{prefix}_concat"
                )
            )
            return f"{prefix}_float"

        weight_float = dequantize(weight_name, weight_scale, weight_zero, "W")
        recurrent_float = dequantize(recurrent_name, recurrent_scale, recurrent_zero, "R")
        inputs = list(node.input[:8])
        inputs[1], inputs[2] = weight_float, recurrent_float
        nodes.append(
            helper.make_node(
                "LSTM",
                inputs,
                list(node.output[:3]),
                name=node.name + "_dequantized",
                domain="",
                **attributes,
            )
        )

    del graph.node[:]
    graph.node.extend(nodes)
    kept = [initializer for initializer in graph.initializer if initializer.name not in dropped]
    del graph.initializer[:]
    graph.initializer.extend(kept)
    onnx.checker.check_model(model)
    onnx.save(model, target)


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(1 << 20), b""):
            digest.update(chunk)
    return digest.hexdigest()


def main() -> None:
    if len(sys.argv) != 3:
        raise SystemExit(f"用法：{sys.argv[0]} <ddddocr-*.whl> <输出目录>")
    wheel, out_dir = Path(sys.argv[1]), Path(sys.argv[2])
    out_dir.mkdir(parents=True, exist_ok=True)

    original = extract(wheel, out_dir)
    converted = out_dir / "common_old.onnx"
    convert(original, converted)
    original.unlink()

    print(f"已写入 {converted}")
    print(f"sha256 {sha256(converted)}")


if __name__ == "__main__":
    main()
