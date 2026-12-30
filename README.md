![Othila 64 — 64-Bit Hybrid ISA](docs/banner_othila64.png)

# Othila 64 & Hipatia Add-ons

**Editor, notebook, grammar and FFI integrations for the Othila 64 & Hipatia Suite.**

**Developed by:** Aggregat 4 - Chile  
**License:** MIT (see [`LICENSE`](LICENSE))

---

## Overview

This package contains the companion integrations for Othila 64 programs
(`.oth`), Othila ISA assembly (`.hisa`), Othila images (`.himg`) and Othila
hardware profiles (`.qprf`). Every component is self-contained, text-first and
designed to align with the deterministic Hipatia toolchain.

| Environment | Component | Capabilities | Entry point |
|---|---|---|---|
| **Notepad++** | UDL + autocomplete | Differentiated highlighting for Othila 64, Hölle-ISA, dtypes, registers and profiles; parameter-aware autocomplete | [`editors/notepadpp/othila64_udl.xml`](editors/notepadpp/othila64_udl.xml), [`othila64_autocomplete.xml`](editors/notepadpp/othila64_autocomplete.xml) |
| **Colab / Kaggle** | IPython magics + notebook | `%%othila` and `%%hisa` cells with HTML diagnostics, cycle metrics, QPU budget, generated assembly and trace output | [`notebooks/othila_magic.py`](notebooks/othila_magic.py), [`Othila64_Colab_Kaggle_Quickstart.ipynb`](notebooks/Othila64_Colab_Kaggle_Quickstart.ipynb) |
| **VS Code** | Extension + LSP client | Shared TextMate grammar, language configuration, stdio `hipatia-lsp` client, diagnostics, completion and hover | [`editors/vscode/`](editors/vscode/) |
| **Neovim** | Single-file Lua plugin | Filetype detection, syntax highlighting, local binary discovery and `hipatia-lsp` startup | [`editors/neovim/othila64.lua`](editors/neovim/othila64.lua) |
| **Zed** | Extension manifest | Othila 64 language declaration, shared grammar and stdio language-server entry | [`editors/zed/extension.toml`](editors/zed/extension.toml) |
| **Rust** | `othila-build` crate | Compiles `.oth` kernels from `build.rs`, validates `.himg`, emits embeddable `&'static [u8]` modules for `#![no_std]` targets | [`compilers-ffi/rust-macro/`](compilers-ffi/rust-macro/) |
| **C / C++** | Runtime ABI header | 80-byte `.himg` header structs, 2 MiB SRAM offset map and C-ABI runtime prototypes | [`compilers-ffi/c-abi/othila_runtime.h`](compilers-ffi/c-abi/othila_runtime.h) |

The unified language grammar and editor behavior live in
[`grammars/othila64.tmLanguage.json`](grammars/othila64.tmLanguage.json) and
[`grammars/language-configuration.json`](grammars/language-configuration.json).
VS Code receives local copies of both files so the extension folder can be
installed independently.

### Prerequisites

The editor and notebook integrations look for the Hipatia executables on
`PATH`, in a workspace-local `./bin/` directory, or through dedicated
environment variables:

- `hipatia-64` — checker, compiler and runner.
- `hipatia-asm` — Othila ISA assembler.
- `hipatia-lsp` — JSON-RPC language server over stdio.

From an Othila 64 source checkout:

```bash
cargo build --release -p hipatia-64 -p hipatia-asm -p hipatia-lsp
mkdir -p bin
cp target/release/hipatia-64 target/release/hipatia-asm target/release/hipatia-lsp bin/
```

For a system-wide installation, copy the same three binaries into a directory
listed on `PATH`, for example `~/.local/bin/hipatia-64`.

---

## Notepad++

1. Open **Language → Define your language → Import** and select
   [`editors/notepadpp/othila64_udl.xml`](editors/notepadpp/othila64_udl.xml).
2. Copy
   [`editors/notepadpp/othila64_autocomplete.xml`](editors/notepadpp/othila64_autocomplete.xml)
   to `%APPDATA%\Notepad++\autoCompletion\othila64.xml`.
3. Restart Notepad++ and open a `.oth`, `.hisa`, `.himg` or `.qprf` file.

The UDL separates control keywords, types, primitive namespaces, Hölle-ISA
mnemonics, register classes, profile keys and `;@oth` source-map annotations.
Autocomplete provides call signatures and parameter hints for the standard
primitives, prelude helpers, QPU gates and attributes.

---

## Colab and Kaggle

Keep `othila_magic.py` beside the notebook (or in `notebooks/`) and make both
`hipatia-64` and `hipatia-asm` available in `PATH`, `./bin/`, or through
`OTHILA_BIN_DIR`. The quickstart notebook configures the magic automatically
and includes three self-contained demos: a two-layer `.i4` neural network, a
Rubidium versus Photonic QPU comparison and a `.cfp16` geometric supercompute
kernel.

Manual setup in any IPython notebook:

```python
%load_ext othila_magic
```

Othila 64 cell:

```python
%%othila --profile rubidium --trace
#![cluster(3)]

fn main() {
    qpu::topo(0);
    qpu::gate("h", 0);
    qpu::gate("cnot", 0, 1);
    let m = qpu::meas(3);
    qpu::sync();
    return;
}
```

Static check only:

```python
%%othila --check --profile photonic
#![cluster(0)]

fn main() {
    return;
}
```

Othila ISA cell:

```python
%%hisa --profile photonic --opt-level 1
.org 0x00180000
_start:
    mov R0, #0
    halt
```

Supported flags:

- `%%othila [--profile <name-or-file>] [--trace] [--check] [--opt-level 0|1]`
- `%%hisa [--profile <name-or-file>] [--opt-level 0|1] [--check]`

`--profile` accepts built-in names (`silicon_gen9`, `rubidium`, `photonic`,
`cryogenic`, or profile variants) and relative `.qprf`/`.qdrv` paths. The
rendered HTML reports compiler diagnostics, instruction and cycle counts,
fusion and barrier counts, weight bytes, QPU coherence usage, execution traps,
the generated `.hisa` with source annotations and optional trace lines.

---

## VS Code

The extension under [`editors/vscode/`](editors/vscode/) has no npm runtime
dependencies. It registers the `othila64` language for `.oth`, `.hisa`,
`.himg`, `.qprf`, `.holle` and `.qdrv` files, launches `hipatia-lsp` over
stdio, forwards `didOpen`/`didChange`/`didClose` notifications and exposes
diagnostics, completion and hover providers.

Local installation:

```bash
mkdir -p ~/.vscode/extensions/othila64-1.0.0
cp -r editors/vscode/. ~/.vscode/extensions/othila64-1.0.0/
```

Alternatively, package and install a VSIX:

```bash
cd editors/vscode
npx @vscode/vsce package --no-dependencies -o othila64.vsix
code --install-extension othila64.vsix
```

Settings:

- `othila64.serverPath` — path or command name for `hipatia-lsp` (default
  `hipatia-lsp`). A `<workspace>/bin/hipatia-lsp` executable is selected before
  resolving the command from `PATH`.
- `othila64.trace.server` — `off`, `messages` or `verbose` JSON-RPC logging in
  the **Othila 64** output channel.

Use **Othila 64: Restart Hipatia LSP** from the command palette after changing
the server path or rebuilding the binary.

---

## Neovim

[`editors/neovim/othila64.lua`](editors/neovim/othila64.lua) is a single-file,
dependency-free plugin. It defines the `othila64` filetype for the Othila
extensions, applies syntax highlighting groups matched to the package palette
and starts `hipatia-lsp` when a buffer is opened.

Standard installation:

```bash
mkdir -p ~/.config/nvim/plugin
cp editors/neovim/othila64.lua ~/.config/nvim/plugin/othila64.lua
```

The file configures itself when sourced from `plugin/`. Binary discovery checks
`OTHILA_LSP_BIN`, then `PATH`, then `bin/hipatia-lsp` in parent directories of
the current file or working directory.

To supply options, set `vim.g.othila64_loaded = 1` before the plugin is sourced
and call `setup()` from your configuration:

```lua
vim.g.othila64_loaded = 1
require("othila64").setup({
  auto_start = true,
  cmd = { "hipatia-lsp" },
  root_markers = { ".git", "Cargo.toml", "profiles", "prelude" },
})
```

When `cmd` is omitted, the plugin resolves `hipatia-lsp` automatically.

---

## Zed

[`editors/zed/extension.toml`](editors/zed/extension.toml) declares the
`othila64` extension, authors it as `Aggregat 4 - Chile` and registers the
Othila file suffixes, comment tokens, shared grammar and `hipatia-lsp` stdio
server.

1. Open the command palette and run **zed: install dev extension**.
2. Select `editors/zed`.
3. Ensure `hipatia-lsp` is discoverable on `PATH` in the Zed environment.
4. Open any `.oth`, `.hisa`, `.himg` or `.qprf` file.

The extension reuses [`grammars/othila64.tmLanguage.json`](grammars/othila64.tmLanguage.json)
as its unified TextMate grammar and [`grammars/language-configuration.json`](grammars/language-configuration.json)
for bracket, indentation and comment behavior.

---

## C and C++ ABI

[`compilers-ffi/c-abi/othila_runtime.h`](compilers-ffi/c-abi/othila_runtime.h)
is a self-contained C11/C++ header guarded by `OTHILA_RUNTIME_H`. It provides:

- `OthilaHimgHeader` — the packed 80-byte little-endian `.himg` header, with
  static layout checks for 80-byte size.
- `OthilaHimgRoSection` — the 16-byte `RO_WEIGHTS` section header.
- The fixed 2 MiB SRAM offset map, including weights, telemetry, NoC frame,
  NoC tag metadata, tensor copy/topology area, scratch, code and reserved
  regions.
- C-ABI prototypes for runtime lifecycle, `othila_load_img`, `othila_step`,
  `othila_run`, `othila_read_tensor` and state inspection helpers.

Minimal runtime loop:

```c
#include "othila_runtime.h"

OthilaRuntime *rt = othila_runtime_create("photonic");
int rc = othila_load_img(rt, image_bytes, image_len, 3);
while (rc == OTHILA_OK && !othila_halted(rt)) {
    rc = othila_step(rt);
}

float real_values[OTHILA_TENSOR_ELEMENTS];
float imag_values[OTHILA_TENSOR_ELEMENTS];
if (rc == OTHILA_OK) {
    rc = othila_read_tensor(rt, 3, OTHILA_TENSOR_T0, 0,
                            real_values, imag_values, OTHILA_TENSOR_ELEMENTS);
}
othila_runtime_destroy(rt);
```

Compile and link against a compatible host runtime library:

```bash
cc -std=c11 -I compilers-ffi/c-abi app.c -lothila_runtime -o app
```

The header is the ABI contract; the application links an implementation that
exports those symbols with C linkage.

---

## Rust build helper

[`compilers-ffi/rust-macro/`](compilers-ffi/rust-macro/) packages the
`othila-build` crate. It runs as a Cargo build dependency on the host, invokes
`hipatia-64 compile`, validates the `HOLL` header and `RO_WEIGHTS` section, and
emits a Rust module containing a `&'static [u8]` for the compiled `.himg`.

`Cargo.toml`:

```toml
[build-dependencies]
othila-build = { path = "../othila-64-addons/compilers-ffi/rust-macro" }
```

`build.rs`:

```rust
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let image = othila_build::compile_othila("kernels/neural_net_c0.oth")
        .profile("silicon_gen9")
        .opt_level(1)
        .emit_hisa(true)
        .compile()?;
    image.emit_embed_module("neural_net_c0.rs", "NEURAL_NET_C0_HIMG")?;
    Ok(())
}
```

`src/lib.rs` of a target crate, including a `#![no_std]` crate:

```rust
include!(concat!(env!("OUT_DIR"), "/neural_net_c0.rs"));
pub fn kernel_image() -> &'static [u8] {
    NEURAL_NET_C0_HIMG
}
```

Builder options include `.profile(...)`, `.opt_level(0|1)`, `.emit_hisa(bool)`,
`.binary(...)`, `.bin_dir(...)`, `.out_dir(...)` and `.output_stem(...)`.
Binary lookup order is explicit `.binary()`, `OTHILA_BIN`, `OTHILA_BIN_DIR`,
explicit `.bin_dir()`, upward search for `bin/`, `target/release/` and
`target/debug/`, then `PATH`.

---

## GitHub Pages

The static landing page is in [`docs/`](docs/):

- [`docs/index.html`](docs/index.html) — responsive add-on catalog, one-step
  install snippets and global community section.
- [`docs/style.css`](docs/style.css) — obsidian, cyan and gold design system.
- [`docs/banner_othila64.png`](docs/banner_othila64.png) — official Othila 64
  header banner, also referenced from this README.

Activation steps:

1. Push the repository to GitHub with the package at the repository root.
2. Open **Settings → Pages**.
3. Under **Build and deployment**, choose **Deploy from a branch**.
4. Select branch `main` and folder `/docs`, then save.
5. Wait for the Pages workflow to publish `docs/index.html`.

The download cards use repository-relative paths (`../editors/...`,
`../notebooks/...`, `../compilers-ffi/...`, `../grammars/...`) so they resolve
when the package is browsed from a checked-out repository or a layout that
preserves the repository paths.

---

## Privacy and release validation

This package contains only technical content authored by **Aggregat 4 - Chile**
under the MIT License. No personal names, private home-directory paths, local
machine names, IP addresses, personal email addresses or non-technical content
are embedded in the add-on files. The release audit verifies:

- JSON and notebook structure (including notebook cells and clean metadata).
- XML well-formedness for both Notepad++ files.
- Python compilation for `othila_magic.py`.
- Lua structural and syntax validation for `othila64.lua`.
- C/C++ header compilation and `othila-build` Rust checks.
- Relative links in `docs/index.html` and the README.
- Zero personal-path or private-hostname matches across the package tree.

---

## License

MIT License — Copyright (c) 2026 **Aggregat 4 - Chile**. See [`LICENSE`](LICENSE).
