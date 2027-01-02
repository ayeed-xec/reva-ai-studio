#!/usr/bin/env bash
# Downloads the AI models and the runtime that story labs run in the student's browser.
# Usage: fetch-models.sh <folder of the built browser notebook>
# The original models are published under Apache 2.0. About 1 GB in total.
set -euo pipefail

reva="${1:?Give the folder that holds the built browser notebook.}/reva"
mkdir -p "$reva/models"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

curl -sSfL https://registry.npmjs.org/@huggingface/transformers/-/transformers-4.4.0.tgz | tar xz -C "$work"
install -m 644 "$work/package/dist/transformers.min.js" "$work/package/LICENSE" "$reva/"
rm -r "$work/package"
curl -sSfL https://registry.npmjs.org/onnxruntime-web/-/onnxruntime-web-1.31.1.tgz | tar xz -C "$work"
install -m 644 "$work"/package/dist/ort-wasm-simd-threaded.asyncify.{mjs,wasm} "$reva/"

fetch() {
  local name="$1" repository="$2"
  shift 2
  mkdir -p "$reva/models/$name/onnx"
  for file in config.json "$@"; do
    [ -s "$reva/models/$name/$file" ] ||
      curl -sSfL --retry 2 -o "$reva/models/$name/$file" "https://huggingface.co/$repository/resolve/main/$file"
  done
}

words="tokenizer.json tokenizer_config.json"
fetch MiniLM Xenova/all-MiniLM-L6-v2 $words onnx/model_quantized.onnx onnx/model_fp16.onnx
fetch DistilBERT Xenova/distilbert-base-uncased-finetuned-sst-2-english $words onnx/model_quantized.onnx
fetch DINOv2 Xenova/dinov2-small preprocessor_config.json onnx/model_quantized.onnx onnx/model_fp16.onnx
fetch Whisper onnx-community/whisper-tiny.en $words generation_config.json preprocessor_config.json \
  onnx/encoder_model_quantized.onnx onnx/encoder_model_fp16.onnx onnx/decoder_model_merged_quantized.onnx
fetch DETR Xenova/detr-resnet-50 preprocessor_config.json onnx/model_quantized.onnx onnx/model_fp16.onnx
fetch Captioner Xenova/vit-gpt2-image-captioning $words generation_config.json preprocessor_config.json \
  onnx/encoder_model_quantized.onnx onnx/decoder_model_merged_quantized.onnx
fetch Granite onnx-community/granite-4.0-350m-ONNX-web $words generation_config.json chat_template.jinja \
  onnx/model_q4f16.onnx onnx/model_q4f16.onnx_data
