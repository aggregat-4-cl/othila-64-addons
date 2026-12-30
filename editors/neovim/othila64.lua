-- Othila 64 & Hipatia Add-ons for Neovim / LazyVim.
-- Single-file, dependency-free plugin: filetype detection, syntax highlighting
-- and automatic hipatia-lsp startup over stdio.
-- Copyright (c) 2026 Aggregat 4 - Chile. MIT License.

local M = {}

local defaults = {
  auto_start = true,
  cmd = nil,
  root_markers = { ".git", "Cargo.toml", "profiles", "prelude" },
}

local config = vim.deepcopy(defaults)
local configured = false
local warned_binary = false

local extensions = {
  oth = "othila64",
  hisa = "othila64",
  himg = "othila64",
  qprf = "othila64",
  holle = "othila64",
  qdrv = "othila64",
}

local function has_othila_extension(name)
  local ext = name:match("%.([A-Za-z0-9_]+)$")
  return ext ~= nil and extensions[ext:lower()] ~= nil
end

local function set_highlights()
  local palette = {
    OthilaKeyword = { fg = "#00f0ff", bold = true },
    OthilaType = { fg = "#f5b041", bold = true },
    OthilaPrimitive = { fg = "#7fdbff" },
    OthilaPrelude = { fg = "#a5d6ff" },
    OthilaMnemonic = { fg = "#ff7b72", bold = true },
    OthilaRegister = { fg = "#d2a8ff" },
    OthilaDirective = { fg = "#a5d6ff" },
    OthilaSection = { fg = "#f5b041" },
    OthilaDType = { fg = "#ffa657" },
    OthilaModifier = { fg = "#ffa657" },
    OthilaAnnotation = { fg = "#f5b041", bold = true },
    OthilaComment = { fg = "#6c7a89", italic = true },
    OthilaString = { fg = "#c3e88d" },
    OthilaNumber = { fg = "#f78c6c" },
    OthilaOperator = { fg = "#c792ea" },
    OthilaProfileKey = { fg = "#a5d6ff", bold = true },
    OthilaProfileValue = { fg = "#f5b041" },
    OthilaCluster = { fg = "#00f0ff", bold = true },
  }
  for name, spec in pairs(palette) do
    vim.api.nvim_set_hl(0, name, spec)
  end
end

local function apply_syntax(bufnr)
  if not vim.api.nvim_buf_is_valid(bufnr) then return end
  vim.api.nvim_buf_call(bufnr, function()
    vim.cmd("syntax clear")
    vim.cmd([[
      syntax keyword OthilaKeyword fn let const static use pub type template return if else for in as mut when decision true false cluster sram align inline profile coherence
      syntax keyword OthilaType Tensor Scalar Acc Page Qubit bool void usize i4 i8 i16 i32 i64 u8 u16 u32 u64 fp8 t2 ci8 cfp16
      syntax keyword OthilaPrelude relu silu gelu rms_norm dense_i4 dense_relu_i4 mlp_i4_2layer bloch_rotate potential_quadratic qec_syndrome_decode bloch_norm bloch_distance vector_cross exceeds
      syntax match OthilaPrimitive /\<\(geo\|qpu\|math\|bio\|noc\|mmu\|clk\|hw\|prelude\)::[A-Za-z_][A-Za-z0-9_]*\>/
      syntax match OthilaRegister /\<\(R\([0-9]\|1[0-5]\)\|T[0-7]\|ACC[0-3]\|SP[0-7]\|Q[0-7]\|C[0-3]\)\>/
      syntax match OthilaCluster /\<C_QPU\>/
      syntax match OthilaMnemonic /\<\(nop\|mov\|add\|sub\|cmp\|jmp\|beq\|bne\|ld64\|st64\|iret\|halt\|dma\.pref\|tload\(\.[A-Za-z0-9_]\+\)\?\|tstore\(\.[A-Za-z0-9_]\+\)\?\|sys\.mmul\(\.[A-Za-z0-9_]\+\)\?\|sys\.fused\(\.[A-Za-z0-9_]\+\)*\|sys\.attn\(\.[A-Za-z0-9_]\+\)\?\|sync\.mem\|sync\.sys\|sync\.noc\|noc\.tx\|noc\.rx\|telem\.rd\|krn\.act\.if\|mmu\.seal\|clk\.gate\|qpu\.topo\|qpu\.gate\(\.[A-Za-z0-9_]\+\)\?\|qpu\.meas\|qpu\.sync\|qpu\.contract\|math\.fft\(\.[A-Za-z0-9_]\+\)\?\|math\.cordic\(\.[A-Za-z0-9_]\+\)*\|math\.pde\(\.[A-Za-z0-9_]\+\)*\|bio\.align\(\.[A-Za-z0-9_]\+\)\?\|bio\.stoch\(\.[A-Za-z0-9_]\+\)\?\|geo\.pyth\(\.[A-Za-z0-9_]\+\)\?\|geo\.vec\.[A-Za-z0-9_]\+|geo\.quad\|geo\.proj\.[A-Za-z0-9_]\+\)\>/
      syntax match OthilaDirective /\%(^\|\s\)\.\(org\|i4row\)\>/
      syntax match OthilaSection /\<\(RO_WEIGHTS\|RO_TOPOLOGY\|SCRATCH\)\>/
      syntax match OthilaDType /\.\(fp8\|i8\|i4\|t2\|ci8\|cfp16\)\>/
      syntax match OthilaModifier /\.\(relu\|silu\|gelu\|rms\|ln\|circ\|hyp\|norm\|dist\|cross\|wedge\|quat\|bloch\|ortho\|stereo\|lap\|grad\)\>/
      syntax match OthilaProfileKey /^\s*\zs\(name\|substrate\|mobility\|COHERENCE_NS\|GATE_NS\|READOUT_NS\|TOPO_NS\|MAX_QUBITS\|NATIVE\|version\|description\)\ze\s*=/
      syntax match OthilaProfileValue /\<\(silicon\|silicon_gen9\|rubidium\|rubidium_tweezers\|neutral_atoms\|photonic\|photonic_fusion\|cryogenic\|superconducting\|dynamic_tweezers\|stream_pipeline\|fixed_lattice\|RX\|RY\|RZ\|H\|CNOT\|CZ\|PHASE\)\>/
      syntax match OthilaAnnotation /;@oth.*$/
      syntax match OthilaComment /;\(@oth\)\@!.*$/
      syntax match OthilaComment /\/\/.*$/
      syntax match OthilaComment /^\s*#\(!\?\[\)\@!.*$/
      syntax region OthilaComment start="/\*" end="\*\//
      syntax match OthilaString /"\(\\.\|[^"\\]\)*"/
      syntax match OthilaNumber /\<0[xX][0-9A-Fa-f_]\+\>\|\<0[bB][01_]\+\>\|\<\d[0-9_]*\>/
      syntax match OthilaOperator /@\|::\|\.\.\|==\|!=\|<=\|>=\|&&\|||\|=>\|->\|[+\-*\/%<>=!&|]/
    ]])
  end)
end

local function find_upward_binary(start_dir)
  if not start_dir or start_dir == "" then return nil end
  local dir = vim.fn.fnamemodify(start_dir, ":p")
  local names = { "bin/hipatia-lsp", "bin/hipatia-lsp.exe" }
  while dir and dir ~= "" do
    for _, name in ipairs(names) do
      local candidate = dir .. "/" .. name
      if vim.fn.executable(candidate) == 1 then return candidate end
    end
    local parent = vim.fn.fnamemodify(dir, ":h")
    if parent == dir then break end
    dir = parent
  end
  return nil
end

local function resolve_binary(bufnr)
  if config.cmd then
    if type(config.cmd) == "table" then return config.cmd end
    return { config.cmd }
  end
  local env_bin = vim.env.OTHILA_LSP_BIN
  if env_bin and env_bin ~= "" and vim.fn.executable(env_bin) == 1 then
    return { env_bin }
  end
  local exe = vim.fn.exepath("hipatia-lsp")
  if exe ~= nil and exe ~= "" then return { exe } end
  local name = vim.api.nvim_buf_get_name(bufnr)
  local start_dir = name ~= "" and vim.fn.fnamemodify(name, ":p:h") or vim.fn.getcwd()
  local local_bin = find_upward_binary(start_dir) or find_upward_binary(vim.fn.getcwd())
  if local_bin then return { local_bin } end
  return nil
end

local function find_root(bufnr)
  local name = vim.api.nvim_buf_get_name(bufnr)
  local start_dir = name ~= "" and vim.fn.fnamemodify(name, ":p:h") or vim.fn.getcwd()
  if vim.fs and vim.fs.root then
    local ok, root = pcall(vim.fs.root, bufnr, config.root_markers)
    if ok and root then return root end
    ok, root = pcall(vim.fs.root, start_dir, config.root_markers)
    if ok and root then return root end
  end
  local dir = vim.fn.fnamemodify(start_dir, ":p")
  while dir and dir ~= "" do
    for _, marker in ipairs(config.root_markers) do
      if vim.fn.glob(dir .. "/" .. marker, false, true)[1] ~= nil then return dir end
    end
    local parent = vim.fn.fnamemodify(dir, ":h")
    if parent == dir then break end
    dir = parent
  end
  return start_dir
end

local function start_lsp(bufnr)
  if not config.auto_start then return end
  if not vim.api.nvim_buf_is_valid(bufnr) then return end
  local cmd = resolve_binary(bufnr)
  if not cmd then
    if not warned_binary then
      warned_binary = true
      vim.notify(
        "Othila 64: hipatia-lsp no se encontró en PATH ni en ./bin/. Colócalo en PATH o en ./bin/hipatia-lsp.",
        vim.log.levels.WARN
      )
    end
    return
  end
  local root_dir = find_root(bufnr)
  local client_id = vim.lsp.start({
    name = "hipatia-lsp",
    cmd = cmd,
    root_dir = root_dir,
    single_file_support = true,
    capabilities = vim.lsp.protocol.make_client_capabilities(),
  }, { bufnr = bufnr })
  if not client_id and not warned_binary then
    warned_binary = true
    vim.notify("Othila 64: no se pudo iniciar hipatia-lsp.", vim.log.levels.WARN)
  end
end

function M.setup(opts)
  config = vim.tbl_deep_extend("force", vim.deepcopy(defaults), opts or {})
  if configured then return end
  configured = true
  set_highlights()

  if vim.filetype and vim.filetype.add then
    vim.filetype.add({ extension = extensions })
  end

  local group = vim.api.nvim_create_augroup("Othila64", { clear = true })
  vim.api.nvim_create_autocmd({ "BufRead", "BufNewFile" }, {
    group = group,
    pattern = { "*.oth", "*.hisa", "*.himg", "*.qprf", "*.holle", "*.qdrv" },
    callback = function(args)
      if vim.bo[args.buf].filetype == "" then
        vim.bo[args.buf].filetype = "othila64"
      end
    end,
  })
  vim.api.nvim_create_autocmd("FileType", {
    group = group,
    pattern = "othila64",
    callback = function(args)
      apply_syntax(args.buf)
      start_lsp(args.buf)
    end,
  })

  for _, buf in ipairs(vim.api.nvim_list_bufs()) do
    if vim.api.nvim_buf_is_valid(buf) and vim.api.nvim_buf_is_loaded(buf) then
      local name = vim.api.nvim_buf_get_name(buf)
      if has_othila_extension(name) and vim.bo[buf].filetype == "" then
        vim.bo[buf].filetype = "othila64"
      elseif vim.bo[buf].filetype == "othila64" then
        apply_syntax(buf)
        start_lsp(buf)
      end
    end
  end
end

function M.highlight(bufnr)
  apply_syntax(bufnr or vim.api.nvim_get_current_buf())
end

function M.start(bufnr)
  start_lsp(bufnr or vim.api.nvim_get_current_buf())
end

-- Auto-load when sourced from plugin/ or required from lua/.
if not vim.g.othila64_loaded then
  vim.g.othila64_loaded = 1
  M.setup()
end

return M
