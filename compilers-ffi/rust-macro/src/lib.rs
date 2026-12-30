#![forbid(unsafe_code)]
//! `othila-build` compiles Othila 64 `.oth` programs into `.himg` images from
//! a Cargo build script and emits an embeddable Rust module.
//!
//! This crate is a host-side `[build-dependencies]` helper: it invokes
//! `hipatia-64` and therefore uses the standard library. The generated module
//! only contains a `&'static [u8]`, so a `#![no_std]` target can embed the image
//! with `include!`:
//!
//! ```ignore
//! // Cargo.toml
//! [build-dependencies]
//! othila-build = { path = "../othila-64-addons/compilers-ffi/rust-macro" }
//!
//! // build.rs
//! fn main() {
//!     let image = othila_build::compile_othila("kernels/neural_net_c0.oth")
//!         .profile("silicon_gen9")
//!         .opt_level(1)
//!         .emit_hisa(true)
//!         .compile()
//!         .expect("compile Othila kernel");
//!     image
//!         .emit_embed_module("neural_net_c0.rs", "NEURAL_NET_C0_HIMG")
//!         .expect("write Othila embed module");
//! }
//!
//! // src/lib.rs (works in a #![no_std] crate)
//! include!(concat!(env!("OUT_DIR"), "/neural_net_c0.rs"));
//! pub fn image() -> &'static [u8] { NEURAL_NET_C0_HIMG }
//! ```
//!
//! Binary discovery order for `hipatia-64`:
//! 1. an explicit [`OthilaBuilder::binary`] path;
//! 2. the `OTHILA_BIN` environment variable;
//! 3. the `OTHILA_BIN_DIR` environment variable;
//! 4. an explicit [`OthilaBuilder::bin_dir`] directory;
//! 5. `bin/`, `target/release/` and `target/debug/` while walking up from the
//!    crate manifest directory;
//! 6. directories listed in `PATH`.
//!
//! Copyright (c) 2026 Aggregat 4 - Chile. MIT License.

use std::env;
use std::ffi::OsString;
use std::fmt;
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::Command;

/// Name of the compiler binary invoked by this crate.
pub const HIPATIA_BINARY: &str = "hipatia-64";

/// Magic bytes at offset 0 of every valid `.himg` image.
pub const HIMG_MAGIC: [u8; 4] = *b"HOLL";

/// Current `.himg` format version.
pub const HIMG_VERSION: u16 = 1;

/// Size in bytes of the `.himg` header.
pub const HIMG_HEADER_SIZE: u16 = 80;

/// Magic bytes of the read-only weights section.
pub const RO_SECTION_MAGIC: &[u8; 10] = b"RO_WEIGHTS";

/// Maximum number of 64-bit instruction words accepted by the assembler.
pub const HIMG_MAX_CODE_WORDS: u32 = 4096;

/// Maximum weight payload size supported by the Othila compiler.
pub const HIMG_MAX_WEIGHT_BYTES: u64 = 65_536;

/// Cargo environment variable naming the build-script output directory.
pub const OUT_DIR_ENV: &str = "OUT_DIR";

/// Errors returned by `othila-build`.
#[derive(Debug)]
pub enum BuildError {
    /// A required environment variable is absent when no builder override was given.
    MissingEnv { name: &'static str },
    /// An explicit binary path or profile file could not be resolved.
    Io {
        action: &'static str,
        path: PathBuf,
        source: io::Error,
    },
    /// The source file is missing or has an unsupported extension.
    InvalidSource { path: PathBuf, reason: &'static str },
    /// `--opt-level` received a value other than 0 or 1.
    InvalidOptLevel(u8),
    /// The output stem or module filename is empty or cannot be represented.
    InvalidOutputName(String),
    /// A generated Rust constant name is not a valid identifier.
    InvalidConstName(String),
    /// `hipatia-64` could not be located.
    BinaryNotFound { searched: String },
    /// `hipatia-64` ran but rejected the input or failed.
    CompileFailed {
        binary: PathBuf,
        source: PathBuf,
        code: Option<i32>,
        stdout: String,
        stderr: String,
    },
    /// The produced `.himg` failed structural validation.
    InvalidImage { path: PathBuf, reason: String },
}

impl fmt::Display for BuildError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingEnv { name } => write!(
                f,
                "environment variable {name} is not set; set it or configure the builder explicitly"
            ),
            Self::Io { action, path, source } => {
                write!(f, "failed to {action} {}: {source}", path.display())
            }
            Self::InvalidSource { path, reason } => {
                write!(f, "invalid Othila source {}: {reason}", path.display())
            }
            Self::InvalidOptLevel(level) => {
                write!(f, "invalid Othila optimization level {level}: expected 0 or 1")
            }
            Self::InvalidOutputName(name) => {
                write!(f, "invalid Othila output name {name:?}")
            }
            Self::InvalidConstName(name) => {
                write!(f, "invalid Rust constant identifier {name:?}")
            }
            Self::BinaryNotFound { searched } => write!(
                f,
                "{HIPATIA_BINARY} was not found ({searched}); place it in ./bin/, add it to PATH, or set OTHILA_BIN/OTHILA_BIN_DIR"
            ),
            Self::CompileFailed {
                binary,
                source,
                code,
                stdout,
                stderr,
            } => {
                write!(
                    f,
                    "{} failed for {} (exit code {})",
                    binary.display(),
                    source.display(),
                    code.map_or_else(|| "terminated by signal".to_string(), |c| c.to_string())
                )?;
                if !stderr.trim().is_empty() {
                    write!(f, "\nstderr:\n{}", stderr.trim())?;
                }
                if !stdout.trim().is_empty() {
                    write!(f, "\nstdout:\n{}", stdout.trim())?;
                }
                Ok(())
            }
            Self::InvalidImage { path, reason } => {
                write!(f, "invalid .himg image {}: {reason}", path.display())
            }
        }
    }
}

impl std::error::Error for BuildError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

/// Builder returned by [`compile_othila`].
///
/// Paths supplied to builder methods are resolved relative to the Cargo
/// package manifest directory (`CARGO_MANIFEST_DIR`) when not absolute.
#[derive(Debug, Clone)]
pub struct OthilaBuilder {
    source: PathBuf,
    manifest_dir: PathBuf,
    out_dir: Option<PathBuf>,
    profile: Option<String>,
    opt_level: Option<u8>,
    emit_hisa: bool,
    binary: Option<PathBuf>,
    bin_dir: Option<PathBuf>,
    output_stem: Option<String>,
}

/// Start configuring a compilation of an Othila 64 source file.
///
/// In a build script, `source` is normally relative to the crate root, for
/// example `"kernels/neural_net_c0.oth"`.
pub fn compile_othila(source: impl AsRef<Path>) -> OthilaBuilder {
    let manifest_dir = env::var_os("CARGO_MANIFEST_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    let manifest_dir = fs::canonicalize(&manifest_dir).unwrap_or(manifest_dir);
    OthilaBuilder {
        source: source.as_ref().to_path_buf(),
        manifest_dir,
        out_dir: None,
        profile: None,
        opt_level: None,
        emit_hisa: false,
        binary: None,
        bin_dir: None,
        output_stem: None,
    }
}

impl OthilaBuilder {
    /// Select a built-in profile name (`silicon_gen9`, `rubidium`, `photonic`,
    /// `cryogenic`) or a relative/absolute `.qprf`/`.qdrv` profile file.
    ///
    /// When omitted, `OTHILA_PROFILE` is consulted and otherwise the compiler
    /// default is used.
    pub fn profile(mut self, profile: impl Into<String>) -> Self {
        self.profile = Some(profile.into());
        self
    }

    /// Pass `--opt-level 0|1` to `hipatia-64`.
    pub fn opt_level(mut self, level: u8) -> Self {
        self.opt_level = Some(level);
        self
    }

    /// Also write the generated `.hisa` assembly to the output directory.
    pub fn emit_hisa(mut self, emit: bool) -> Self {
        self.emit_hisa = emit;
        self
    }

    /// Use an explicit `hipatia-64` executable path.
    pub fn binary(mut self, path: impl AsRef<Path>) -> Self {
        self.binary = Some(path.as_ref().to_path_buf());
        self
    }

    /// Search for `hipatia-64` in this directory before the default locations.
    pub fn bin_dir(mut self, path: impl AsRef<Path>) -> Self {
        self.bin_dir = Some(path.as_ref().to_path_buf());
        self
    }

    /// Override the output directory (defaults to `OUT_DIR`).
    pub fn out_dir(mut self, path: impl AsRef<Path>) -> Self {
        self.out_dir = Some(path.as_ref().to_path_buf());
        self
    }

    /// Override the output file stem (defaults to the source file stem).
    /// The image is written as `<stem>.himg` and, when requested,
    /// `<stem>.hisa`.
    pub fn output_stem(mut self, stem: impl Into<String>) -> Self {
        self.output_stem = Some(stem.into());
        self
    }

    /// Compile the source and validate the resulting `.himg`.
    ///
    /// This emits Cargo `rerun-if-changed` and `rerun-if-env-changed`
    /// directives on stdout for build-script use.
    pub fn compile(self) -> Result<Artifact, BuildError> {
        if let Some(level) = self.opt_level {
            if level > 1 {
                return Err(BuildError::InvalidOptLevel(level));
            }
        }

        let source = self.resolve_source()?;
        emit_rerun_if_changed(&source);
        println!("cargo:rerun-if-env-changed=OTHILA_BIN");
        println!("cargo:rerun-if-env-changed=OTHILA_BIN_DIR");
        println!("cargo:rerun-if-env-changed=OTHILA_PROFILE");

        let out_dir = self.resolve_out_dir()?;
        fs::create_dir_all(&out_dir).map_err(|source| BuildError::Io {
            action: "create output directory",
            path: out_dir.clone(),
            source,
        })?;
        let out_dir = fs::canonicalize(&out_dir).unwrap_or(out_dir);

        let stem = self.resolve_stem(&source)?;
        let himg_path = out_dir.join(format!("{stem}.himg"));
        let hisa_path = if self.emit_hisa {
            Some(out_dir.join(format!("{stem}.hisa")))
        } else {
            None
        };

        let profile = self.resolve_profile()?;
        let binary = self.resolve_binary()?;

        let mut command = Command::new(&binary);
        command
            .arg("compile")
            .arg(&source)
            .arg("-o")
            .arg(&himg_path)
            .current_dir(&self.manifest_dir);
        if let Some(hisa) = &hisa_path {
            command.arg("--emit-hisa").arg(hisa);
        }
        if let Some(profile) = &profile {
            command.arg("--profile").arg(profile);
        }
        if let Some(level) = self.opt_level {
            command.arg("--opt-level").arg(level.to_string());
        }

        let output = command.output().map_err(|source| BuildError::Io {
            action: "execute hipatia-64",
            path: binary.clone(),
            source,
        })?;
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
        if !output.status.success() {
            let _ = fs::remove_file(&himg_path);
            if let Some(hisa) = &hisa_path {
                let _ = fs::remove_file(hisa);
            }
            return Err(BuildError::CompileFailed {
                binary,
                source,
                code: output.status.code(),
                stdout,
                stderr,
            });
        }

        let info = validate_himg(&himg_path)?;
        if let Some(hisa) = &hisa_path {
            if !hisa.is_file() {
                return Err(BuildError::InvalidImage {
                    path: hisa.clone(),
                    reason: "hipatia-64 did not emit the requested .hisa file".to_string(),
                });
            }
        }

        Ok(Artifact {
            himg_path,
            hisa_path,
            out_dir,
            profile,
            info,
        })
    }

    fn resolve_source(&self) -> Result<PathBuf, BuildError> {
        let source = resolve_path(&self.manifest_dir, &self.source);
        let extension = source.extension().and_then(|ext| ext.to_str());
        if !matches!(extension, Some(ext) if ext.eq_ignore_ascii_case("oth")) {
            return Err(BuildError::InvalidSource {
                path: source,
                reason: "expected a file with the .oth extension",
            });
        }
        let canonical = fs::canonicalize(&source).map_err(|source_err| BuildError::Io {
            action: "read Othila source",
            path: source,
            source: source_err,
        })?;
        if !canonical.is_file() {
            return Err(BuildError::InvalidSource {
                path: canonical,
                reason: "source path is not a regular file",
            });
        }
        Ok(canonical)
    }

    fn resolve_out_dir(&self) -> Result<PathBuf, BuildError> {
        if let Some(path) = &self.out_dir {
            let path = resolve_path(&self.manifest_dir, path);
            return Ok(path);
        }
        match env::var_os(OUT_DIR_ENV) {
            Some(value) if !value.is_empty() => Ok(PathBuf::from(value)),
            _ => Err(BuildError::MissingEnv { name: OUT_DIR_ENV }),
        }
    }

    fn resolve_stem(&self, source: &Path) -> Result<String, BuildError> {
        let stem = if let Some(stem) = &self.output_stem {
            stem.clone()
        } else {
            source
                .file_stem()
                .and_then(|value| value.to_str())
                .map(str::to_string)
                .ok_or_else(|| BuildError::InvalidOutputName(source.display().to_string()))?
        };
        if stem.is_empty()
            || stem == "."
            || stem == ".."
            || stem.contains('/')
            || stem.contains('\\')
            || stem.contains('\0')
        {
            return Err(BuildError::InvalidOutputName(stem));
        }
        Ok(stem)
    }

    fn resolve_profile(&self) -> Result<Option<String>, BuildError> {
        let profile = match &self.profile {
            Some(profile) if !profile.trim().is_empty() => profile.trim().to_string(),
            Some(_) => {
                return Err(BuildError::InvalidSource {
                    path: self.source.clone(),
                    reason: "profile name cannot be empty",
                });
            }
            None => match env::var("OTHILA_PROFILE") {
                Ok(profile) if !profile.trim().is_empty() => profile.trim().to_string(),
                _ => return Ok(None),
            },
        };

        let candidate = resolve_path(&self.manifest_dir, Path::new(&profile));
        let is_file = candidate.is_file();
        let looks_like_path = profile.ends_with(".qprf")
            || profile.ends_with(".qdrv")
            || profile.contains('/')
            || profile.contains('\\');
        if is_file || looks_like_path {
            let canonical = fs::canonicalize(&candidate).map_err(|source| BuildError::Io {
                action: "read Othila profile",
                path: candidate,
                source,
            })?;
            emit_rerun_if_changed(&canonical);
            Ok(Some(canonical.to_string_lossy().into_owned()))
        } else {
            Ok(Some(profile))
        }
    }

    fn resolve_binary(&self) -> Result<PathBuf, BuildError> {
        let mut searched: Vec<String> = Vec::new();

        if let Some(path) = &self.binary {
            let candidate = resolve_path(&self.manifest_dir, path);
            if is_executable_file(&candidate) {
                return Ok(candidate);
            }
            return Err(BuildError::BinaryNotFound {
                searched: format!("explicit binary path {}", candidate.display()),
            });
        }

        if let Some(value) = env::var_os("OTHILA_BIN") {
            if !value.is_empty() {
                let candidate = resolve_path(&self.manifest_dir, Path::new(&value));
                if is_executable_file(&candidate) {
                    return Ok(candidate);
                }
                searched.push(format!("OTHILA_BIN={}", candidate.display()));
            }
        }

        let mut directories: Vec<PathBuf> = Vec::new();
        if let Some(value) = env::var_os("OTHILA_BIN_DIR") {
            if !value.is_empty() {
                directories.push(resolve_path(&self.manifest_dir, Path::new(&value)));
            }
        }
        if let Some(dir) = &self.bin_dir {
            directories.push(resolve_path(&self.manifest_dir, dir));
        }

        let cwd = env::current_dir().ok();
        let mut bases: Vec<PathBuf> = vec![self.manifest_dir.clone()];
        if let Some(cwd) = cwd {
            let cwd = fs::canonicalize(&cwd).unwrap_or(cwd);
            if !bases.contains(&cwd) {
                bases.push(cwd);
            }
        }
        for base in &bases {
            let mut current = Some(base.as_path());
            while let Some(dir) = current {
                directories.push(dir.join("bin"));
                directories.push(dir.join("target").join("release"));
                directories.push(dir.join("target").join("debug"));
                current = dir.parent();
            }
        }

        for dir in &directories {
            if let Some(found) = find_binary_in(dir) {
                return Ok(found);
            }
        }
        searched.push(format!(
            "searched {} candidate directories and PATH",
            directories.len()
        ));

        if let Some(paths) = env::var_os("PATH") {
            for dir in env::split_paths(&paths) {
                if let Some(found) = find_binary_in(&dir) {
                    return Ok(found);
                }
            }
        }
        searched.push("PATH".to_string());

        Err(BuildError::BinaryNotFound {
            searched: searched.join("; "),
        })
    }
}

/// Result of a successful compilation.
#[derive(Debug, Clone)]
pub struct Artifact {
    himg_path: PathBuf,
    hisa_path: Option<PathBuf>,
    out_dir: PathBuf,
    profile: Option<String>,
    info: ImageInfo,
}

/// Structural facts read from the validated `.himg` header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageInfo {
    /// Entry program counter.
    pub entry_pc: u64,
    /// Base address of the code words in SRAM.
    pub code_base: u64,
    /// Number of 64-bit code words.
    pub code_words: u32,
    /// Header flags word.
    pub flags: u32,
    /// Base address of the read-only weights in SRAM.
    pub weight_addr: u64,
    /// Number of payload bytes in the `RO_WEIGHTS` section.
    pub weight_len: u32,
}

impl Artifact {
    /// Path to the generated `.himg` image.
    pub fn himg_path(&self) -> &Path {
        &self.himg_path
    }

    /// Path to the generated `.hisa` assembly, when `emit_hisa(true)` was set.
    pub fn hisa_path(&self) -> Option<&Path> {
        self.hisa_path.as_deref()
    }

    /// Output directory used for this artifact.
    pub fn out_dir(&self) -> &Path {
        &self.out_dir
    }

    /// Built-in profile name or canonical `.qprf` path passed to the compiler.
    pub fn profile(&self) -> Option<&str> {
        self.profile.as_deref()
    }

    /// Parsed header information.
    pub fn info(&self) -> ImageInfo {
        self.info
    }

    /// Read the complete `.himg` bytes.
    pub fn bytes(&self) -> Result<Vec<u8>, BuildError> {
        fs::read(&self.himg_path).map_err(|source| BuildError::Io {
            action: "read .himg image",
            path: self.himg_path.clone(),
            source,
        })
    }

    /// Write a Rust source file that embeds the `.himg` as a `&'static [u8]`.
    ///
    /// `module_path` is resolved relative to the artifact output directory
    /// (`OUT_DIR` by default). Include the resulting file from any crate,
    /// including `#![no_std]` targets:
    ///
    /// ```ignore
    /// include!(concat!(env!("OUT_DIR"), "/neural_net_c0.rs"));
    /// pub static IMAGE: &[u8] = NEURAL_NET_C0_HIMG;
    /// ```
    ///
    /// The generated module uses `include_bytes!(concat!(env!("OUT_DIR"), ...))`
    /// when the image lives in Cargo's `OUT_DIR`, avoiding absolute paths in
    /// the generated source. Returns the path of the written module.
    pub fn emit_embed_module(
        &self,
        module_path: impl AsRef<Path>,
        const_name: &str,
    ) -> Result<PathBuf, BuildError> {
        validate_const_name(const_name)?;
        let module_path = resolve_path(&self.out_dir, module_path.as_ref());
        if let Some(parent) = module_path.parent() {
            fs::create_dir_all(parent).map_err(|source| BuildError::Io {
                action: "create embed module directory",
                path: parent.to_path_buf(),
                source,
            })?;
        }

        let file_name = self
            .himg_path
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| {
                BuildError::InvalidOutputName(self.himg_path.display().to_string())
            })?;

        let cargo_out_dir = env::var_os(OUT_DIR_ENV)
            .map(PathBuf::from)
            .and_then(|path| fs::canonicalize(path).ok());
        let image_dir = fs::canonicalize(&self.out_dir).unwrap_or_else(|_| self.out_dir.clone());
        let include_expr = if cargo_out_dir.as_deref() == Some(image_dir.as_path()) {
            format!(
                "concat!(env!(\"OUT_DIR\"), \"/\", {})",
                rust_string_literal(file_name)
            )
        } else {
            rust_string_literal(&portable_path(&self.himg_path))
        };

        let module = format!(
            "// @generated by othila-build {version}. Do not edit by hand.\n\
             // Othila 64 & Hipatia Add-ons - Aggregat 4 - Chile (MIT).\n\
             pub const {const_name}: &[u8] = include_bytes!({include_expr});\n",
            version = env!("CARGO_PKG_VERSION"),
        );
        fs::write(&module_path, module).map_err(|source| BuildError::Io {
            action: "write embed module",
            path: module_path.clone(),
            source,
        })?;
        Ok(module_path)
    }
}

fn resolve_path(base: &Path, path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        base.join(path)
    }
}

fn emit_rerun_if_changed(path: &Path) {
    println!("cargo:rerun-if-changed={}", path.display());
}

fn candidate_names() -> Vec<OsString> {
    let mut names = Vec::new();
    if cfg!(windows) {
        names.push(OsString::from(format!("{HIPATIA_BINARY}.exe")));
    }
    names.push(OsString::from(HIPATIA_BINARY));
    names
}

fn is_executable_file(path: &Path) -> bool {
    let metadata = match fs::metadata(path) {
        Ok(metadata) => metadata,
        Err(_) => return false,
    };
    if !metadata.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o111 == 0 {
            return false;
        }
    }
    true
}

fn find_binary_in(directory: &Path) -> Option<PathBuf> {
    for name in candidate_names() {
        let candidate = directory.join(name);
        if is_executable_file(&candidate) {
            return Some(fs::canonicalize(&candidate).unwrap_or(candidate));
        }
    }
    None
}

fn validate_himg(path: &Path) -> Result<ImageInfo, BuildError> {
    let invalid = |reason: &str| BuildError::InvalidImage {
        path: path.to_path_buf(),
        reason: reason.to_string(),
    };
    let mut file = File::open(path).map_err(|source| BuildError::Io {
        action: "open generated .himg",
        path: path.to_path_buf(),
        source,
    })?;
    let mut header = [0u8; HIMG_HEADER_SIZE as usize];
    file.read_exact(&mut header)
        .map_err(|_| invalid("image is shorter than the 80-byte header"))?;

    if header[0..4] != HIMG_MAGIC {
        return Err(invalid("missing HOLL magic"));
    }
    let version = u16::from_le_bytes([header[4], header[5]]);
    if version != HIMG_VERSION {
        return Err(invalid("unsupported .himg version"));
    }
    let header_size = u16::from_le_bytes([header[6], header[7]]);
    if header_size != HIMG_HEADER_SIZE {
        return Err(invalid("unexpected header size"));
    }
    let entry_pc = read_u64_le(&header, 40);
    let code_base = read_u64_le(&header, 48);
    let code_words = read_u32_le(&header, 56);
    let flags = read_u32_le(&header, 60);
    let weight_addr = read_u64_le(&header, 64);
    let weight_len64 = read_u64_le(&header, 72);
    if code_words == 0 || code_words > HIMG_MAX_CODE_WORDS {
        return Err(invalid("code word count is out of range"));
    }
    if weight_len64 > u32::MAX as u64 || weight_len64 > HIMG_MAX_WEIGHT_BYTES {
        return Err(invalid("weight payload exceeds 64 KiB"));
    }
    let weight_len = weight_len64 as u32;

    let ro_offset = (HIMG_HEADER_SIZE as u64)
        .checked_add(u64::from(code_words) * 8)
        .ok_or_else(|| invalid("code section offset overflow"))?;
    let expected_len = ro_offset
        .checked_add(16)
        .and_then(|value| value.checked_add(weight_len64))
        .ok_or_else(|| invalid("image length overflow"))?;
    let actual_len = file
        .metadata()
        .map_err(|source| BuildError::Io {
            action: "inspect generated .himg",
            path: path.to_path_buf(),
            source,
        })?
        .len();
    if actual_len < expected_len {
        return Err(invalid("image is truncated relative to its header"));
    }

    file.seek(SeekFrom::Start(ro_offset))
        .map_err(|source| BuildError::Io {
            action: "seek in generated .himg",
            path: path.to_path_buf(),
            source,
        })?;
    let mut ro = [0u8; 16];
    file.read_exact(&mut ro)
        .map_err(|_| invalid("missing RO_WEIGHTS section header"))?;
    if &ro[0..10] != RO_SECTION_MAGIC {
        return Err(invalid("missing RO_WEIGHTS magic"));
    }
    let section_len = read_u32_le(&ro, 12);
    if section_len != weight_len {
        return Err(invalid("RO_WEIGHTS length does not match header"));
    }

    Ok(ImageInfo {
        entry_pc,
        code_base,
        code_words,
        flags,
        weight_addr,
        weight_len,
    })
}

fn read_u32_le(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ])
}

fn read_u64_le(bytes: &[u8], offset: usize) -> u64 {
    u64::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
        bytes[offset + 4],
        bytes[offset + 5],
        bytes[offset + 6],
        bytes[offset + 7],
    ])
}

fn validate_const_name(name: &str) -> Result<(), BuildError> {
    let mut chars = name.chars();
    let valid_start = matches!(chars.next(), Some(ch) if ch == '_' || ch.is_ascii_alphabetic());
    let valid_rest = chars.all(|ch| ch == '_' || ch.is_ascii_alphanumeric());
    if !valid_start || !valid_rest || is_rust_keyword(name) {
        return Err(BuildError::InvalidConstName(name.to_string()));
    }
    Ok(())
}

fn is_rust_keyword(name: &str) -> bool {
    matches!(
        name,
        "as" | "async"
            | "await"
            | "break"
            | "const"
            | "continue"
            | "crate"
            | "dyn"
            | "else"
            | "enum"
            | "extern"
            | "false"
            | "fn"
            | "for"
            | "if"
            | "impl"
            | "in"
            | "let"
            | "loop"
            | "match"
            | "mod"
            | "move"
            | "mut"
            | "pub"
            | "ref"
            | "return"
            | "self"
            | "Self"
            | "static"
            | "struct"
            | "super"
            | "trait"
            | "true"
            | "type"
            | "unsafe"
            | "use"
            | "where"
            | "while"
            | "abstract"
            | "become"
            | "box"
            | "do"
            | "final"
            | "gen"
            | "macro"
            | "override"
            | "priv"
            | "try"
            | "typeof"
            | "unsized"
            | "virtual"
            | "yield"
    )
}

fn rust_string_literal(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ch if ch.is_control() => {
                out.push_str(&format!("\\u{{{:X}}}", ch as u32));
            }
            ch => out.push(ch),
        }
    }
    out.push('"');
    out
}

fn portable_path(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_identifiers() {
        assert!(validate_const_name("NET_HIMG").is_ok());
        assert!(validate_const_name("_IMG_1").is_ok());
        assert!(validate_const_name("type").is_err());
        assert!(validate_const_name("1IMG").is_err());
        assert!(validate_const_name("").is_err());
        assert!(validate_const_name("bad-name").is_err());
    }

    #[test]
    fn escapes_string_literals() {
        assert_eq!(rust_string_literal("net.himg"), "\"net.himg\"");
        assert_eq!(rust_string_literal("a\"b\\c"), "\"a\\\"b\\\\c\"");
        assert_eq!(rust_string_literal("a\nb"), "\"a\\nb\"");
    }

    #[test]
    fn rejects_bad_opt_level() {
        let result = compile_othila("kernel.oth").opt_level(2).compile();
        assert!(matches!(result, Err(BuildError::InvalidOptLevel(2))));
    }
}
