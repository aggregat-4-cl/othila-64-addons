"""IPython cell magics for Othila 64 and Othila ISA (Hipatia toolchain).

Usage in Google Colab, Kaggle or Jupyter:

    %load_ext othila_magic

    %%othila [--profile <name-or-file>] [--trace] [--check] [--opt-level 0|1]
    # Othila 64 source

    %%hisa [--profile <name-or-file>] [--opt-level 0|1]
    ; Othila ISA assembly

The extension invokes ``hipatia-64`` and ``hipatia-asm`` found in ``PATH`` or
``./bin/`` and renders diagnostics, cycle metrics, QPU coherence budgets,
generated ``.hisa`` and execution traces as clean HTML.

Copyright (c) 2026 Aggregat 4 - Chile. MIT License.
"""

from __future__ import annotations

import html
import json
import os
import re
import shlex
import shutil
import subprocess
import tempfile
from pathlib import Path
from typing import Any, Dict, List, Optional, Sequence, Tuple

try:
    from IPython.core.error import UsageError
    from IPython.core.magic import Magics, cell_magic, magics_class
    from IPython.display import HTML, display
except ImportError as exc:  # pragma: no cover - IPython is present in notebooks
    raise ImportError(
        "othila_magic requires IPython (available in Jupyter, Google Colab and Kaggle)"
    ) from exc


_CSS = """
.oth-wrap{font-family:-apple-system,BlinkMacSystemFont,"Segoe UI",Roboto,Helvetica,Arial,sans-serif;
color:#e6edf3;background:#0a0e17;border:1px solid #1f2a3a;border-radius:14px;padding:18px 20px;
margin:8px 0 18px;line-height:1.45;box-shadow:0 12px 32px rgba(0,0,0,.35);overflow:hidden}
.oth-head{display:flex;align-items:center;justify-content:space-between;gap:12px;flex-wrap:wrap;
border-bottom:1px solid #1f2a3a;padding-bottom:12px;margin-bottom:14px}
.oth-title{font-size:16px;font-weight:700;letter-spacing:.02em;color:#00f0ff}
.oth-sub{font-size:12px;color:#9fb0c3}
.oth-badge{font-size:11px;font-weight:700;letter-spacing:.04em;text-transform:uppercase;
border:1px solid rgba(0,240,255,.35);color:#00f0ff;border-radius:999px;padding:4px 10px;background:rgba(0,240,255,.08)}
.oth-badge.gold{color:#f5b041;border-color:rgba(245,176,65,.4);background:rgba(245,176,65,.09)}
.oth-grid{display:grid;grid-template-columns:repeat(auto-fit,minmax(150px,1fr));gap:10px;margin:12px 0}
.oth-card{background:#0f1623;border:1px solid #1f2a3a;border-radius:10px;padding:10px 12px;min-width:0}
.oth-card span{display:block;font-size:10px;letter-spacing:.08em;text-transform:uppercase;color:#8fa3b8;margin-bottom:4px}
.oth-card strong{display:block;font-size:15px;color:#e6edf3;word-break:break-word}
.oth-card small{display:block;font-size:11px;color:#9fb0c3;margin-top:4px}
.oth-card.cyan strong{color:#00f0ff}.oth-card.gold strong{color:#f5b041}
.oth-ok{background:rgba(0,240,255,.08);border:1px solid rgba(0,240,255,.3);color:#8ff8ff;
border-radius:8px;padding:9px 11px;font-size:13px;font-weight:600}
.oth-diags{display:flex;flex-direction:column;gap:8px;margin:10px 0}
.oth-diag{border-radius:8px;padding:10px 12px;font-size:13px;border:1px solid #1f2a3a;background:#0f1623}
.oth-diag.error{border-left:4px solid #ff7b72;background:rgba(255,123,114,.07)}
.oth-diag.warning{border-left:4px solid #f5b041;background:rgba(245,176,65,.07)}
.oth-diag .code{font-family:ui-monospace,SFMono-Regular,Menlo,Consolas,monospace;font-weight:700}
.oth-diag.error .code{color:#ff9b93}.oth-diag.warning .code{color:#f5b041}
.oth-diag .loc{font-family:ui-monospace,SFMono-Regular,Menlo,Consolas,monospace;color:#9fb0c3;font-size:12px}
.oth-diag .help{color:#a9bdd2;font-size:12px;margin-top:5px;padding-left:10px;border-left:2px solid #2a3a52}
.oth-meter{height:8px;border-radius:999px;background:#182334;overflow:hidden;margin-top:6px}
.oth-meter i{display:block;height:100%;background:linear-gradient(90deg,#00f0ff,#f5b041)}
.oth-details{margin-top:12px;border:1px solid #1f2a3a;border-radius:10px;background:#0c131e;overflow:hidden}
.oth-details summary{cursor:pointer;padding:10px 12px;font-size:13px;font-weight:600;color:#cfe3f5;user-select:none}
.oth-details summary:hover{background:#111c2c}
.oth-details .oth-pre{margin:0;border-top:1px solid #1f2a3a;border-radius:0}
.oth-pre{margin:10px 0 0;padding:12px 14px;background:#070b12;color:#d8e2ee;border:1px solid #1f2a3a;border-radius:9px;
font-family:ui-monospace,SFMono-Regular,Menlo,Consolas,monospace;font-size:12px;line-height:1.55;
overflow:auto;max-height:420px;white-space:pre;tab-size:4}
.oth-comment{color:#6c7a89;font-style:italic}
.oth-annotation{color:#f5b041;font-weight:600}
.oth-directive{color:#a5d6ff}
.oth-label{color:#d2a8ff}
.oth-errorbox{border-left:4px solid #ff7b72;background:rgba(255,123,114,.08)}
.oth-empty{color:#9fb0c3;font-size:13px}
@media(max-width:560px){.oth-wrap{padding:14px}.oth-card strong{font-size:14px}}
"""

_HISA_LINE_COMMENT = re.compile(r"^\s*;")
_HISA_LABEL = re.compile(r"^\s*[A-Za-z_][A-Za-z0-9_]*\s*:")
_HISA_DIRECTIVE = re.compile(r"^\s*\.(?:org|i4row)\b")


def _escape(value: Any) -> str:
    return html.escape(str(value), quote=True)


def _find_binary(name: str) -> Optional[str]:
    names = [name]
    if os.name == "nt":
        names.append(name + ".exe")
    env_dir = os.environ.get("OTHILA_BIN_DIR")
    for candidate_name in names:
        if env_dir:
            candidate = Path(env_dir).expanduser() / candidate_name
            if candidate.is_file() and os.access(candidate, os.X_OK):
                return str(candidate)
        found = shutil.which(candidate_name)
        if found:
            return found
        local = Path.cwd() / "bin" / candidate_name
        if local.is_file() and os.access(local, os.X_OK):
            return str(local)
    return None


def _run(command: Sequence[str], cwd: Path) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        list(command),
        cwd=str(cwd),
        text=True,
        capture_output=True,
        timeout=120,
        check=False,
    )


def _resolve_profile(profile: Optional[str], base_cwd: Path) -> Optional[str]:
    if not profile:
        return None
    low = profile.lower()
    if low.endswith(".qprf") or low.endswith(".qdrv") or "/" in profile or "\\" in profile:
        path = Path(profile).expanduser()
        if not path.is_absolute():
            path = base_cwd / path
        return str(path)
    return profile


def _parse_kv(line: str) -> Dict[str, str]:
    return dict(re.findall(r"([A-Za-z_][A-Za-z0-9_]*)=(\[[^\]]*\]|\S+)", line))


def _extract_json_array(text: str) -> List[Dict[str, Any]]:
    text = (text or "").strip()
    if not text:
        return []
    try:
        value = json.loads(text)
        return value if isinstance(value, list) else []
    except json.JSONDecodeError:
        start = text.find("[")
        end = text.rfind("]")
        if start >= 0 and end > start:
            try:
                value = json.loads(text[start : end + 1])
                return value if isinstance(value, list) else []
            except json.JSONDecodeError:
                return []
        return []


def _parse_othila_args(line: str) -> Dict[str, Any]:
    tokens = shlex.split(line or "")
    opts: Dict[str, Any] = {
        "profile": None,
        "trace": False,
        "check_only": False,
        "opt_level": None,
    }
    index = 0
    while index < len(tokens):
        token = tokens[index]
        if token == "--profile":
            index += 1
            if index >= len(tokens):
                raise ValueError("--profile requiere un nombre de perfil o una ruta .qprf")
            opts["profile"] = tokens[index]
        elif token.startswith("--profile="):
            opts["profile"] = token.split("=", 1)[1]
            if not opts["profile"]:
                raise ValueError("--profile requiere un valor no vacío")
        elif token == "--trace":
            opts["trace"] = True
        elif token == "--check":
            opts["check_only"] = True
        elif token == "--opt-level":
            index += 1
            if index >= len(tokens) or tokens[index] not in ("0", "1"):
                raise ValueError("--opt-level debe ser 0 o 1")
            opts["opt_level"] = int(tokens[index])
        elif token.startswith("--opt-level="):
            value = token.split("=", 1)[1]
            if value not in ("0", "1"):
                raise ValueError("--opt-level debe ser 0 o 1")
            opts["opt_level"] = int(value)
        else:
            raise ValueError(
                f"opción no reconocida {token!r}; usa --profile, --trace, --check o --opt-level"
            )
        index += 1
    return opts


def _parse_hisa_args(line: str) -> Dict[str, Any]:
    tokens = shlex.split(line or "")
    opts: Dict[str, Any] = {"profile": None, "opt_level": None, "check_only": False}
    index = 0
    while index < len(tokens):
        token = tokens[index]
        if token == "--profile":
            index += 1
            if index >= len(tokens):
                raise ValueError("--profile requiere un nombre de perfil o una ruta .qprf")
            opts["profile"] = tokens[index]
        elif token.startswith("--profile="):
            opts["profile"] = token.split("=", 1)[1]
        elif token == "--opt-level":
            index += 1
            if index >= len(tokens) or tokens[index] not in ("0", "1"):
                raise ValueError("--opt-level debe ser 0 o 1")
            opts["opt_level"] = int(tokens[index])
        elif token.startswith("--opt-level="):
            value = token.split("=", 1)[1]
            if value not in ("0", "1"):
                raise ValueError("--opt-level debe ser 0 o 1")
            opts["opt_level"] = int(value)
        elif token == "--check":
            opts["check_only"] = True
        else:
            raise ValueError(
                f"opción no reconocida {token!r}; usa --profile, --opt-level o --check"
            )
        index += 1
    return opts


def _card(label: str, value: Any, sub: str = "", tone: str = "") -> str:
    sub_html = f"<small>{_escape(sub)}</small>" if sub else ""
    return (
        f'<div class="oth-card {tone}"><span>{_escape(label)}</span>'
        f"<strong>{_escape(value)}</strong>{sub_html}</div>"
    )


def _diagnostics_html(diags: List[Dict[str, Any]]) -> str:
    if not diags:
        return '<div class="oth-ok">Sin diagnósticos: la verificación estática terminó limpia.</div>'
    blocks = []
    for item in diags:
        severity = item.get("severity", 1)
        css = "error" if severity == 1 else "warning"
        code = item.get("code_name") or f"E{int(item.get('code', 0)):04d}"
        location = "{file}:{line}:{col}".format(
            file=item.get("file", "cell.oth"),
            line=item.get("line", "?"),
            col=item.get("column", "?"),
        )
        message = item.get("message", "")
        help_text = item.get("help", "")
        help_html = (
            f'<div class="help">ayuda: {_escape(help_text)}</div>' if help_text else ""
        )
        blocks.append(
            f'<div class="oth-diag {css}"><div><span class="code">{_escape(code)}</span> '
            f'<span class="loc">{_escape(location)}</span></div>'
            f"<div>{_escape(message)}</div>{help_html}</div>"
        )
    return '<div class="oth-diags">' + "".join(blocks) + "</div>"


def _code_html(source: str) -> str:
    escaped_lines = []
    for line in source.splitlines():
        escaped = html.escape(line)
        if not escaped:
            escaped_lines.append("")
            continue
        if line.lstrip().startswith(";@oth"):
            escaped = f'<span class="oth-annotation">{escaped}</span>'
        elif _HISA_LINE_COMMENT.match(line):
            escaped = f'<span class="oth-comment">{escaped}</span>'
        elif _HISA_DIRECTIVE.match(line):
            escaped = f'<span class="oth-directive">{escaped}</span>'
        elif _HISA_LABEL.match(line):
            escaped = f'<span class="oth-label">{escaped}</span>'
        escaped_lines.append(escaped)
    return "\n".join(escaped_lines)


def _raw_details(title: str, sections: Sequence[Tuple[str, str]], opened: bool = False) -> str:
    parts = []
    for label, content in sections:
        if content is None:
            continue
        content = content.strip()
        if not content:
            continue
        parts.append(
            f"<div class=\"oth-sub\" style=\"margin:10px 0 4px\">{_escape(label)}</div>"
            f'<pre class="oth-pre">{_escape(content)}</pre>'
        )
    if not parts:
        return ""
    flag = " open" if opened else ""
    return (
        f'<details class="oth-details"{flag}><summary>{_escape(title)}</summary>'
        + "".join(parts)
        + "</details>"
    )


def _wrap(title: str, badge: str, body: str) -> str:
    return (
        '<div class="oth-wrap">'
        f'<style>{_CSS}</style>'
        '<div class="oth-head"><div><div class="oth-title">Othila 64 &amp; Hipatia</div>'
        f'<div class="oth-sub">{_escape(title)}</div></div>'
        f'<div class="oth-badge gold">{_escape(badge)}</div></div>'
        f"{body}</div>"
    )


def _missing_binary_html(binary: str, source_name: str) -> str:
    return _wrap(
        "Extensión mágica de notebook",
        f"{source_name}",
        '<div class="oth-diag error"><span class="code">BINARIO NO ENCONTRADO</span>'
        f"<div>No se encontró <code>{_escape(binary)}</code> en <code>PATH</code> ni en "
        f"<code>./bin/</code>.</div><div class=\"help\">Coloca el binario en "
        f"<code>./bin/{_escape(binary)}</code>, agrega su directorio al <code>PATH</code> "
        "o define <code>OTHILA_BIN_DIR</code>. La suite Hipatia se compila con "
        "<code>cargo build --release -p hipatia-64 -p hipatia-asm</code>.</div></div>",
    )


def _parse_compile(stdout: str) -> Dict[str, Any]:
    result: Dict[str, Any] = {}
    for line in stdout.splitlines():
        line = line.strip()
        if line.startswith("compile OK:"):
            match = re.search(
                r"\((\d+)\s+palabras,\s+(\d+)\s+bytes de pesos,\s+entry=0x([0-9A-Fa-f]+)\)",
                line,
            )
            if match:
                result["words"] = int(match.group(1))
                result["weight_bytes"] = int(match.group(2))
                result["entry"] = "0x" + match.group(3).upper()
        elif line.startswith("profile="):
            result.update(_parse_kv(line))
        elif line.startswith("emit-hisa OK:"):
            result["emit_hisa"] = line.split(":", 1)[1].strip()
    return result


def _parse_run(stdout: str) -> Dict[str, Any]:
    result: Dict[str, Any] = {"status": None, "trace": []}
    for line in stdout.splitlines():
        stripped = line.strip()
        if stripped.startswith("run OK:") or stripped.startswith("run TRAP:"):
            status, rest = stripped.split(":", 1)
            result["status"] = status.replace("run ", "")
            result.update(_parse_kv(rest))
        elif stripped.startswith("pages "):
            result.update(_parse_kv(stripped))
        elif stripped.startswith("tensors:"):
            result["tensors"] = stripped
        elif stripped.startswith("trace:"):
            result["trace"].append(stripped)
    return result


def _qpu_card(compile_info: Dict[str, Any], run_info: Dict[str, Any]) -> str:
    budget_raw = run_info.get("budget_ns") if run_info else None
    elapsed_raw = run_info.get("qpu_ns") if run_info else None
    estimated_raw = compile_info.get("qpu_ns")
    if budget_raw is not None and str(budget_raw).isdigit():
        budget = int(budget_raw)
    else:
        budget = 0
    if elapsed_raw is not None and str(elapsed_raw).isdigit():
        used = int(elapsed_raw)
    elif estimated_raw is not None and str(estimated_raw).isdigit():
        used = int(estimated_raw)
    else:
        used = 0
    if budget > 0:
        pct = min(100.0, (used / budget) * 100.0)
        sub = f"presupuesto {budget} ns · {pct:.1f}% usado"
        meter = f'<div class="oth-meter"><i style="width:{pct:.1f}%"></i></div>'
        value = f"{used} / {budget} ns"
        tone = "gold" if pct >= 80 else "cyan"
    else:
        value = f"{used} ns"
        sub = "perfil sin nodo QPU (COHERENCE_NS=0)"
        meter = ""
        tone = ""
    return (
        f'<div class="oth-card {tone}"><span>QPU / COHERENCE_NS</span>'
        f"<strong>{_escape(value)}</strong><small>{_escape(sub)}</small>{meter}</div>"
    )


def execute_othila_cell(
    source: str,
    profile: Optional[str] = None,
    trace: bool = False,
    check_only: bool = False,
    opt_level: Optional[int] = None,
) -> str:
    """Compile/check/run an Othila 64 cell and return self-contained HTML."""
    binary = _find_binary("hipatia-64")
    if not binary:
        return _missing_binary_html("hipatia-64", ".oth")
    base_cwd = Path.cwd()
    profile_arg = _resolve_profile(profile, base_cwd)
    try:
        with tempfile.TemporaryDirectory(prefix="othila_magic_") as tmp_name:
            tmp = Path(tmp_name)
            (tmp / "cell.oth").write_text(source or "", encoding="utf-8")

            check_cmd = [binary, "check", "cell.oth", "--diagnostics=json"]
            if profile_arg:
                check_cmd += ["--profile", profile_arg]
            check_res = _run(check_cmd, tmp)
            diags = _extract_json_array(check_res.stdout)
            has_error = any(int(d.get("severity", 1)) == 1 for d in diags)

            if check_only:
                body = _diagnostics_html(diags)
                if not diags and check_res.returncode != 0:
                    body = (
                        '<div class="oth-diag error"><span class="code">ERROR</span>'
                        f"<div>{_escape((check_res.stderr or check_res.stdout).strip())}</div></div>"
                    )
                raw = _raw_details(
                    "Salida de hipatia-64 check",
                    [("stdout", check_res.stdout), ("stderr", check_res.stderr)],
                )
                return _wrap("Verificación estática (--check)", ".oth", body + raw)

            if has_error or (diags and int(diags[0].get("severity", 1)) == 1):
                body = _diagnostics_html(diags)
                raw = _raw_details(
                    "Salida de hipatia-64 check",
                    [("stdout", check_res.stdout), ("stderr", check_res.stderr)],
                )
                return _wrap("Errores de compilación Othila 64", ".oth", body + raw)

            if check_res.returncode != 0 and not diags:
                body = (
                    '<div class="oth-diag error"><span class="code">ERROR DE HERRAMIENTA</span>'
                    f"<div>{_escape((check_res.stderr or check_res.stdout).strip())}</div></div>"
                )
                return _wrap("Error al ejecutar hipatia-64", ".oth", body)

            compile_cmd = [
                binary,
                "compile",
                "cell.oth",
                "--emit-hisa",
                "cell.hisa",
                "-o",
                "cell.himg",
            ]
            if profile_arg:
                compile_cmd += ["--profile", profile_arg]
            if opt_level is not None:
                compile_cmd += ["--opt-level", str(opt_level)]
            compile_res = _run(compile_cmd, tmp)
            if compile_res.returncode != 0:
                body = _diagnostics_html(diags)
                body += (
                    '<div class="oth-diag error oth-errorbox"><span class="code">COMPILE FAIL</span>'
                    f"<div>{_escape((compile_res.stderr or compile_res.stdout).strip())}</div></div>"
                )
                return _wrap("Error de compilación Othila 64", ".oth", body)
            compile_info = _parse_compile(compile_res.stdout)

            hisa_path = tmp / "cell.hisa"
            hisa_text = hisa_path.read_text(encoding="utf-8", errors="replace") if hisa_path.exists() else ""
            image_path = tmp / "cell.himg"
            image_size = image_path.stat().st_size if image_path.exists() else 0

            run_info: Dict[str, Any] = {}
            run_res: Optional[subprocess.CompletedProcess[str]] = None
            if not check_only:
                run_cmd = [binary, "run", "cell.oth"]
                if profile_arg:
                    run_cmd += ["--profile", profile_arg]
                if trace:
                    run_cmd.append("--trace")
                run_res = _run(run_cmd, tmp)
                run_info = _parse_run(run_res.stdout)

            cards = [
                _card("Perfil", compile_info.get("profile", profile or "silicon_gen9")),
                _card("Clúster", compile_info.get("cluster", "?")),
                _card("Instrucciones", compile_info.get("instructions", "?")),
                _card("Ciclos estimados", compile_info.get("est_cycles", "?")),
                _card(
                    "Fusiones / barreras",
                    f"{compile_info.get('fusions', '?')} / {compile_info.get('barriers', '?')}",
                ),
                _card("Pesos", f"{compile_info.get('weight_bytes', '?')} B", f"imagen {image_size} B"),
                _qpu_card(compile_info, run_info),
            ]
            if run_res is not None:
                status = run_info.get("status") or ("OK" if run_res.returncode == 0 else "TRAP")
                cycles = run_info.get("cycles_total", "?")
                steps = run_info.get("steps", "?")
                cards.append(
                    _card(
                        "Ejecución",
                        status,
                        f"{steps} pasos · {cycles} ciclos · trap={run_info.get('trap', 'none')}",
                        "cyan" if status == "OK" else "gold",
                    )
                )
            else:
                cards.append(_card("SRAM usada", compile_info.get("sram_used", "?")))

            body = '<div class="oth-grid">' + "".join(cards) + "</div>"
            body += _diagnostics_html(diags)

            trace_lines = run_info.get("trace", []) if run_info else []
            if trace and trace_lines:
                body += (
                    f'<details class="oth-details" open><summary>Traza de ejecución '
                    f"({len(trace_lines)} pasos rastreados)</summary>"
                    f'<pre class="oth-pre">{_escape(chr(10).join(trace_lines))}</pre></details>'
                )
            elif trace and run_res is not None:
                body += '<div class="oth-empty">La ejecución no emitió líneas trace.</div>'

            lines_count = len(hisa_text.splitlines())
            body += (
                f'<details class="oth-details" open><summary>Othila ISA generado · '
                f"cell.hisa ({lines_count} líneas)</summary>"
                f'<pre class="oth-pre"><code>{_code_html(hisa_text)}</code></pre></details>'
            )

            raw_sections = []
            if compile_res.stdout:
                raw_sections.append(("hipatia-64 compile · stdout", compile_res.stdout))
            if compile_res.stderr:
                raw_sections.append(("hipatia-64 compile · stderr", compile_res.stderr))
            if run_res is not None:
                if run_res.stdout and not trace:
                    raw_sections.append(("hipatia-64 run · stdout", run_res.stdout))
                elif run_res.stdout:
                    non_trace = "\n".join(
                        line for line in run_res.stdout.splitlines() if not line.startswith("trace:")
                    )
                    if non_trace.strip():
                        raw_sections.append(("hipatia-64 run · stdout (sin traza)", non_trace))
                if run_res.stderr:
                    raw_sections.append(("hipatia-64 run · stderr", run_res.stderr))
            body += _raw_details("Salida completa de las herramientas", raw_sections)

            if run_res is not None and run_res.returncode != 0:
                body += (
                    '<div class="oth-diag error oth-errorbox"><span class="code">RUN TRAP</span>'
                    f"<div>{_escape((run_res.stderr or run_res.stdout).strip())}</div></div>"
                )
            badge = ".oth" + (" · check" if check_only else "")
            return _wrap("Verificación, compilación y ejecución Othila 64", badge, body)
    except (OSError, subprocess.SubprocessError) as exc:
        return _wrap(
            "Error de la extensión mágica",
            ".oth",
            '<div class="oth-diag error"><span class="code">EJECUCIÓN</span>'
            f"<div>{_escape(exc)}</div></div>",
        )


def execute_hisa_cell(
    source: str,
    profile: Optional[str] = None,
    opt_level: Optional[int] = None,
    check_only: bool = False,
) -> str:
    """Assemble an Othila ISA cell with hipatia-asm and return self-contained HTML."""
    binary = _find_binary("hipatia-asm")
    if not binary:
        return _missing_binary_html("hipatia-asm", ".hisa")
    base_cwd = Path.cwd()
    profile_arg = _resolve_profile(profile, base_cwd)
    try:
        with tempfile.TemporaryDirectory(prefix="othila_magic_") as tmp_name:
            tmp = Path(tmp_name)
            (tmp / "cell.hisa").write_text(source or "", encoding="utf-8")
            assemble_cmd = [binary, "cell.hisa", "-o", "cell.himg"]
            if profile_arg:
                assemble_cmd += ["--profile", profile_arg]
            if opt_level is not None:
                assemble_cmd += ["--opt-level", str(opt_level)]
            res = _run(assemble_cmd, tmp)
            if res.returncode != 0:
                body = (
                    '<div class="oth-diag error"><span class="code">ASSEMBLE FAIL</span>'
                    f"<div>{_escape((res.stderr or res.stdout).strip())}</div></div>"
                )
                return _wrap("Error de ensamblado Othila ISA", ".hisa", body)

            info: Dict[str, Any] = {}
            for line in res.stdout.splitlines():
                stripped = line.strip()
                if stripped.startswith("hipatia-asm OK:"):
                    match = re.search(
                        r"\((\d+)\s+palabras,\s+(\d+)\s+bytes de pesos,\s+entry=0x([0-9A-Fa-f]+)\)",
                        stripped,
                    )
                    if match:
                        info["words"] = int(match.group(1))
                        info["weight_bytes"] = int(match.group(2))
                        info["entry"] = "0x" + match.group(3).upper()
                elif stripped.startswith("profile="):
                    info.update(_parse_kv(stripped))
            image_path = tmp / "cell.himg"
            image_size = image_path.stat().st_size if image_path.exists() else 0

            cards = [
                _card("Perfil", info.get("profile", profile or "silicon_gen9")),
                _card("Instrucciones", info.get("words", "?")),
                _card("Pesos", f"{info.get('weight_bytes', '?')} B", f"imagen {image_size} B"),
                _card("Entry PC", info.get("entry", "?")),
                _card("Opt level", info.get("opt_level", opt_level if opt_level is not None else 0)),
                _card(
                    "Optimizador",
                    f"fused={info.get('fused', '?')} · reordered={info.get('reordered', '?')}",
                    f"saved_cycles={info.get('saved_cycles', '?')}",
                ),
            ]
            body = '<div class="oth-grid">' + "".join(cards) + "</div>"
            badge = ".hisa" + (" · check" if check_only else "")
            body += (
                f'<details class="oth-details" open><summary>Othila ISA ensamblado · '
                f"cell.hisa ({len((source or '').splitlines())} líneas)</summary>"
                f'<pre class="oth-pre"><code>{_code_html(source or "")}</code></pre></details>'
            )
            body += _raw_details(
                "Salida de hipatia-asm",
                [("stdout", res.stdout), ("stderr", res.stderr)],
            )
            return _wrap("Ensamblado Othila ISA (.hisa → .himg)", badge, body)
    except (OSError, subprocess.SubprocessError) as exc:
        return _wrap(
            "Error de la extensión mágica",
            ".hisa",
            '<div class="oth-diag error"><span class="code">EJECUCIÓN</span>'
            f"<div>{_escape(exc)}</div></div>",
        )


@magics_class
class OthilaMagics(Magics):
    @cell_magic
    def othila(self, line: str, cell: str) -> None:
        try:
            opts = _parse_othila_args(line)
        except ValueError as exc:
            raise UsageError(f"%%othila: {exc}") from exc
        display(HTML(execute_othila_cell(cell, **opts)))

    @cell_magic
    def hisa(self, line: str, cell: str) -> None:
        try:
            opts = _parse_hisa_args(line)
        except ValueError as exc:
            raise UsageError(f"%%hisa: {exc}") from exc
        display(HTML(execute_hisa_cell(cell, **opts)))


def load_ipython_extension(ipython: Any) -> None:
    ipython.register_magics(OthilaMagics)


def unload_ipython_extension(ipython: Any) -> None:  # pragma: no cover
    _ = ipython
