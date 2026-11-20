# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 The Contributors to Eclipse OpenSOVD (see CONTRIBUTORS)
"""Reject actual native Rust-library dependencies, not cfg-gated source names."""

import pathlib
import sys

for filename in sys.argv[1:]:
    labels = pathlib.Path(filename).read_text().splitlines()
    assert any("//src/common:common" in label for label in labels), labels
    assert any("_core" in label for label in labels), labels
    native = [label for label in labels if "iceoryx2" in label or "fault_transport_iceoryx2" in label]
    assert not native, native
print("Both core Rust-library dependency graphs are native-free")
