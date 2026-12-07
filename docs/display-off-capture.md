# 自动熄屏与采集时间戳故障

## 排查结论

用户确认触发场景为 Windows 自动超时熄屏。错误来自 `capture/timeline.rs` 对 WASAPI 包时间戳的校验：当前包时间戳小于或等于上一包时，返回 `CAPTURE_TIMESTAMP_INVALID` 并停止采集。

本次安装版日志中，Source 运行约 **21 分 20.85 秒**后失败，串流报告只有采集错误，协议与 PCM 管道错误为空。最后一个正常进度包为 480 帧、48 kHz；保存的是上一包快照，没有出错包的 QPC 数值，不能进一步判定是重复还是倒退，也不能确定驱动内部原因。

快照中的 `timestamp_errors=0` 只统计 WASAPI 显式时间戳错误标志，而且快照来自已接受的包；软件检测到非递增时间戳仍可能终止采集。附近有 Kernel-Power 566 / SessionUnlock 事件，未查到相邻的睡眠 42 / 恢复 107 事件；这些仅是时间相关证据，不证明显示器、驱动或 Modern Standby 的具体因果关系。

已确认的代码缺口是：原有保持唤醒只请求 `PowerRequestSystemRequired`。它阻止自动睡眠，却不阻止自动熄屏；本次安装版设置中 `keepAwake` 已开启。[Microsoft 电源请求说明](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-powersetrequest)区分系统与显示器请求，需要同时请求两者来保持系统和屏幕唤醒。

## 更改行为

- 复用原 `keepAwake` 设置，默认开启，设置页显示“串流中保持系统唤醒”。请求在串流建立后获取，停止、失败或退出收尾时释放；收尾超时保留会话预留时也会释放。仅预览电平、未串流和托盘空闲时不阻止熄屏，界面此时会在窗口不可见或显示器熄灭后停止采集，恢复可见时自动重建。
- 同一电源请求对象依次获取 SystemRequired、DisplayRequired。第二项失败撤销第一项，不发布成功状态；错误保留 Windows 信息并归类为 `AWAKE_FAILED`。
- 关闭开关时销毁请求对象，退出时释放请求并关闭句柄；不修改全局电源计划或用户设置。[Microsoft PowerCreateRequest 文档](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-powercreaterequest)说明 CloseHandle 会清理对象。
- 保留时间戳校验、Source/Session 生命周期和音频帧顺序。此次采用避免自动熄屏的缓解措施，没有宣称修复底层驱动。

手动睡眠、合盖、强制策略等不在此措施的保证范围内。Windows 对电源请求有策略和用户操作方面的限制，不能将本次改动理解为睡眠/恢复完整支持。

## 故障记录与空间限制

终止性的 `timeline_fault` 即使未开启逐包诊断、没有串流订阅，也会提交到现有 Source 异步日志。记录出错包编号、可用帧数、设备位置、flags、当前及上一包 QPC，以及读取故障时的本机 QPC。重复/倒退错误文本也包含两个包的时间戳，供界面及报告排查。

`packet_qpc_100ns` 与 `previous_packet_qpc_100ns` 是 WASAPI 已换算的 **100 ns 单位**；`read_qpc_ticks` 是本机原始计数，需结合 `capture_start.qpc_frequency` 换算，不能直接相减。[GetBuffer 文档](https://learn.microsoft.com/en-us/windows/win32/api/audioclient/nf-audioclient-iaudiocaptureclient-getbuffer)定义了包时间戳单位。

没有新增逐包常驻写盘。记录沿用 Source **32 条非阻塞队列**，`source-startup.jsonl` 当前及上一段各 **2 MiB**，并受目录 **256 MiB / 256 文件**保留规则约束。队列满、磁盘错误等仍可能丢记录，状态会报告丢失/写入错误；错误处理不依赖落盘成功。完整规则见[日志限制](log-retention.md)。

## 验证与复测

- 核心：93 通过、8 项硬件检查默认忽略；加强倒退数值及错误类别断言，检查未启用逐包诊断时的故障 JSON 字段。
- 桌面：9 通过；覆盖两类请求顺序、系统失败、显示器失败后的撤销、撤销失败信息、重复开关与真实 Windows 句柄释放。
- 前端：脚本 23、DOM 28 通过；验证新说明、保存等待、错误类别、回退和重试；类型检查、生产及模拟 UI 构建通过。

桌面测试实际调用 Windows 电源 API，但没有等待真实显示器超时。未执行 HomePod 播放或自动熄屏实机复现。

使用重新构建的程序复测：确认设置页开关开启，持续播放并等待超过 Windows 显示器空闲超时，检查屏幕保持亮起且采集正常。关闭开关或退出后，Windows 应恢复原有超时行为。若仍出现时间戳异常，保留对应报告及 Source 日志中的 `timeline_fault`，继续比较包时间戳与本机计数。

## 2026-11-24 补充：开机后首次播放

刚开机（QPC 约 61 秒）启动后，来源空闲采集约 37 秒，开始播放时报错。故障包设备位置为 1766880 + 480 = 1767360，与上一包**逐帧连续**，flags 为 0，但时间戳比上一包早 18 ms。这说明音频没有缺失或重复，只是音频引擎在渲染流启动时重新锚定了回环时间戳；此前 11-23 的一次故障也是同类回退（57 ms，带 discontinuity 标志）。

现在 `validate_packet_timestamp` 在位置连续、无时间戳错误标志且回退不超过 250 ms 时接受新时间戳并继续，记录 `timestamp_rebased`（含回退毫秒数）到 `source-startup.jsonl`。位置不连续、带错误标志或回退超过 250 ms 时仍按原规则停止。回退发生在等待静音对齐阶段时，下一次对齐最多多修剪回退量对应的帧。

## 2026-12-07 补充：不连续标记重锚定与开机自启延迟

- **带 `DATA_DISCONTINUITY` 的回环重锚定**：12 月日志中除位置连续的回退外，还观测到开机后虚拟音频驱动（如 VoiceMeeter）初始化完成时在单个 loopback 包上同时出现 `AUDCLNT_BUFFERFLAGS_DATA_DISCONTINUITY`（`flags=1`）、设备位置小幅前跳（例如 `+417` 帧）和 QPC 时间戳回退（约 `56.8 ms`）。现在 `validate_packet_timestamp` 在 loopback 模式下遇到 `DATA_DISCONTINUITY`、前跳不超过 250 ms（`rate / 4`）且时间戳回退不超过 250 ms 时同样接受新锚点，由 `Timeline::plan` 按前跳帧数补静音并计入 60 秒缺口修复预算（最多 5 次 / 500 ms），同时在 `source-startup.jsonl` 记录 `timestamp_rebased`；位置倒退、非 loopback 来源或超过 250 ms 仍停止。
- **开机自启延迟 30 秒**：开机自启写入 `--autostart` 参数，应用在获得单实例信号后等待 30 秒再初始化音频与界面，等待物理声卡和虚拟音频驱动就绪；等待期间用户若手动启动应用，单实例唤醒事件会立即结束等待并打开窗口。
