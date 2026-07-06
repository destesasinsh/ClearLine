# ClearLine

ClearLine 是一个 Windows-only 的通用麦克风降噪工具。

目标用户流程：选择真实麦克风设备，ClearLine 对输入做实时降噪，然后把处理后的音频输出到现有虚拟音频线 / 虚拟麦克风设备。用户再把该虚拟设备设为 Windows 默认录音设备，使 Discord、微信、QQ、浏览器会议、游戏语音等应用都使用降噪后的输入。

## 当前 MVP 范围

第一轮先实现可编译的项目骨架、音频管线基础抽象和最小可验证的本地音频入口：

- Rust workspace。
- `clearline-core`：设备枚举、输入/输出设备选择、降噪器 trait、直通/占位降噪器、管线状态。
- `clearline-app`：基于 `eframe/egui` 的中文桌面 UI。
- Windows 上通过 `cpal` 枚举输入和输出设备。
- Windows 上启动输入 stream、输出 stream，并通过环形缓冲做直通输出。
- 直通阶段会让输出 stream 使用输入采样率，并在写入缓冲前做基础声道转换，避免输入/输出默认格式不一致导致电子音。
- 输出端启动时会等待约 20ms 预缓冲，避免启动瞬间误报欠载。
- 音频回调会复用临时缓冲，减少实时路径中的堆分配和延迟抖动。
- `FrameChunker` 可以把连续音频样本切成固定大小帧，并保留不足一帧的尾部样本，为 RNNoise / DeepFilterNet 接入做准备。
- `LowLatencySuppressor` 已走固定帧处理路径：当前按约 10ms 帧切片，首帧凑满前输出短暂静音。
- `rnnoise` feature 下已初步接入 `nnnoiseless`，在 `48kHz` 输入下启用真实低延迟降噪；多声道输入会先 downmix 到 mono 送入 RNNoise，再 upmix 回原声道数。`柔和 / 标准 / 强力` 三档强度已同步作用于 RNNoise：柔和会混入少量原始人声降低电子感，标准保持当前模型输出，强力会对低 VAD 非语音帧做额外轻度压制。非 48kHz 格式暂时自动使用无降噪安全回退，避免错误格式导致失真。
- `HighQualitySuppressor` 已接入本地 `adaptive-quality-v1` 高质量模式：按约 20ms 固定帧估计噪声底并平滑增益，复用同一套 `柔和 / 标准 / 强力` 降噪强度，优先降低稳定底噪，同时尽量保留明显语音。`deepfilternet` feature 下已接入 DeepFilterNet ONNX 模型调用，当前使用官方 `deep_filter` / `tract` 后端，并通过 `deepfilternet-tract-worker` 后台推理线程运行模型，避免在音频处理路径里直接阻塞。
- 设备页已提供可选 DeepFilterNet 模型目录输入框，当前会校验目录内是否存在 `enc.onnx`、`erb_dec.onnx`、`df_dec.onnx` 和 `config.ini`，并在设备页和状态页显示校验结果；当用户选择“高质量降噪”且目录有效时，启动后会选择 `deepfilternet-tract-worker` 后端。
- 可选 `抗风噪增强` 前处理：高通滤波、低频冲击限幅和 soft limiter，用于强风噪、喷麦等场景。
- 显示实时输入电平、实际处理后端、降噪强度、抗风噪状态、DeepFilterNet 模型目录校验状态、输入/输出格式、固定帧大小、缓冲水位、估算缓冲延迟、算法帧延迟、欠载样本和溢出丢弃样本。
- 顶部常驻开启/关闭开关，主界面只保留“设备 / 状态”两个 tab；默认进入设备页。
- 用户可选降噪模式只保留“低延迟降噪 / 高质量降噪”，默认使用低延迟降噪；无降噪直通仅作为内部测试和格式不兼容时的安全回退，不再作为 UI 模式入口。
- UI 会显示版本号、debug/release 构建类型和 Git commit，方便区分测试 exe。
- 本地设置会保存到 `%APPDATA%\ClearLine\settings.json`：输入/输出设备、降噪模式、强度、抗风噪开关和 DeepFilterNet 模型目录会在下次启动时恢复。
- 输出设备区域提供“打开声音设置”按钮，方便用户把虚拟音频线的录音端手动设为 Windows 默认录音设备；当前不自动修改系统默认设备。
- 运行中会锁定输入/输出设备、降噪模式和 DeepFilterNet 模型目录等影响当前音频链路的设置，避免 UI 修改与实际运行配置不一致。
- 非 Windows 主机只保证开发期可编译；设备枚举返回空列表。

当前不实现：

- 自研 Windows 虚拟音频驱动。
- DeepFilterNet 后台推理队列容量、迟到帧补偿策略和状态页诊断阈值调优。
- 完整采样率 / 声道数格式协商和重采样。
- 自动设置 Windows 默认录音设备。
- 账号系统、云端处理、多麦克风混音、直播声卡功能。

## 项目结构

```text
.
├── Cargo.toml
├── clearline-core/
│   ├── Cargo.toml
│   └── src/
│       ├── device.rs
│       ├── frame.rs
│       ├── lib.rs
│       ├── pipeline.rs
│       ├── preprocess.rs
│       └── suppressor.rs
├── clearline-app/
│   ├── Cargo.toml
│   └── src/
│       ├── main.rs
│       └── settings.rs
└── docs/
    ├── mvp.md
    └── superpowers/
```

## 开发命令

格式化：

```bash
cargo fmt
```

检查整个 workspace：

```bash
cargo check
```

运行 core 测试：

```bash
cargo test -p clearline-core
```

运行带 RNNoise 后端的 core 测试：

```bash
cargo test -p clearline-core --features rnnoise
```

运行桌面 UI：

```bash
cargo run -p clearline-app
```

构建 Windows release exe：

```bash
cargo build -p clearline-app --release
```

如果在 WSL 中调用 Windows Rust 工具链，本机可用命令是：

```bash
/mnt/c/Users/DHX/.cargo/bin/cargo.exe build -p clearline-app --release
```

默认产物：

```text
target/release/clearline-app.exe
```

设置文件：

```text
%APPDATA%\ClearLine\settings.json
```

删除该文件可恢复默认选择。

手动设置默认录音设备：在 ClearLine 的输出设备区域点击“打开声音设置”，然后在 Windows 中把虚拟音频线的录音端设为默认录音设备。

运行中修改设置：启动降噪后，输入/输出设备、降噪模式和 DeepFilterNet 模型目录需要先停止后再修改；“打开声音设置”仍可使用。

当前也可以复制为更面向用户的文件名：

```text
dist/ClearLine.exe
```

检查 Windows Authenticode 签名：

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\check-authenticode.ps1 -Path .\dist\ClearLine.exe
```

本地开发构建默认未签名，可能被 Windows 11 Smart App Control 阻止运行。详见 [`docs/windows-signing.md`](docs/windows-signing.md)。

## 当前核心接口

- `DeviceEnumerator`：音频输入/输出设备枚举接口。
- `CpalDeviceEnumerator`：Windows CPAL 输入/输出设备枚举实现。
- `InputDeviceSelector`：记录并解析用户选择的输入设备。
- `OutputDeviceSelector`：记录并解析用户选择的输出设备。
- `FrameChunker`：把连续音频流切成固定大小帧。
- `WindNoiseReducer`：可选抗风噪前处理，高通滤波后再做冲击限幅和 soft limiter。
- `NoiseSuppressor`：降噪器 trait。
- `BypassSuppressor`：无降噪直通，仅用于内部测试管线和安全回退，不作为用户可选模式。
- `LowLatencySuppressor`：低延迟模式，已通过 `FrameChunker` 进入固定帧处理路径；`rnnoise` feature 下会在 48kHz 输入启用 `nnnoiseless` 后端，多声道会内部 downmix/upmix，并支持 `柔和 / 标准 / 强力` 三档强度，否则使用无降噪安全回退。
- `DeepFilterNetModelBundle`：解析 DeepFilterNet ONNX 模型资源目录，要求包含 `enc.onnx`、`erb_dec.onnx`、`df_dec.onnx` 和 `config.ini`。
- `HighQualitySuppressor`：高质量模式，当前默认使用本地 `adaptive-quality-v1` 自适应噪声底和增益平滑后端，支持同一套 `柔和 / 标准 / 强力` 三档；`deepfilternet` feature 下可通过有效模型包构造 `deepfilternet-tract-worker` 后端，在后台推理线程中调用 ONNX 模型。
- UI 模型目录校验：设备页可以填写 DeepFilterNet ONNX 模型目录；当前做本地文件存在性检查、高质量模式配置传递和模型加载。
- `SuppressorRuntimeInfo`：描述当前降噪器后端名称、固定帧大小和是否为真实降噪后端。
- `PipelineRuntimeInfo`：描述运行中的输入格式、输出格式和降噪器运行时信息。
- `PipelineState`：`Stopped` / `Starting` / `Running` / `Error`。

## 下一步建议

1. 根据高质量模式实测结果继续调整后台推理队列容量、迟到帧补偿策略和状态页诊断阈值。
2. 明确 DeepFilterNet 模型资源打包/选择方式，并在加载失败时给 UI 更明确的回退提示。
3. 实测抗风噪增强的听感，并根据强风噪/喷麦样本微调高通截止频率、冲击阈值和 limiter 曲线。
4. 根据延迟与缓冲诊断的实测结果，调整缓冲容量、预缓冲和高质量模式帧策略。
5. 补充 44.1kHz 真实设备测试；当前没有对应设备，先保留为后续兼容性验证项。
6. 封装 Windows 默认录音设备设置接口，避免在 UI 层写死 Windows API。
