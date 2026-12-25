#!/usr/bin/env bash
set -euo pipefail
export RUSTFLAGS="${RUSTFLAGS:--C target-cpu=native}"

# Arch installs the toolkit under /opt/cuda. It may not be on PATH yet.
if [[ -x "${CUDA_HOME:-/opt/cuda}/bin/nvcc" ]]; then
    export CUDA_HOME="${CUDA_HOME:-/opt/cuda}"
    export PATH="$CUDA_HOME/bin:$PATH"
fi

features=()
if [[ "${TAUT_CUDA:-auto}" != 0 ]] && command -v nvcc >/dev/null; then
    # Candle 0.10 uses cudarc's CUDA 13.4 bindings with the 13.5 toolkit.
    if nvcc --version | grep -q 'release 13\.5,'; then
        export CUDARC_CUDA_VERSION="${CUDARC_CUDA_VERSION:-13040}"
    fi
    features=(--features cuda)
    echo 'Building with NVIDIA CUDA and CPU support.'
elif [[ "${TAUT_CUDA:-auto}" == 1 ]]; then
    echo 'CUDA requested but nvcc is missing. Install the CUDA toolkit.' >&2
    exit 1
else
    echo 'Building for CPU only.'
fi

cargo build --release --jobs "$(nproc)" "${features[@]}" "$@"
