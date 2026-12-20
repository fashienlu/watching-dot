# Watching Dot 联合发布候选 · 8 MiB + 0.7.2 (25)

**暂停发布。不得先切 Web。** Windows 内嵌程序尚未编译通过。安卓仍需正式签署和独立的通知验收结论。本次只做隔离构建与静态预览。

## 基线与文件

Big 隔离目录 D:\WDJoint24\RC2。仅使用 RC2 内的两件候选，早前产物已被取代。分支内 frontend/react-console 是较早预览，仍为 2 MiB，不得将其 dist 当作本轮正式候选。生产 Web 的独立配置、私网清单和编译产物留在 Big，仓库保存可复现的差异、测试及合成截图。

|对象|SHA-256|
|---|---|
|正式 watching-dot.exe 与 12 月 20 日归档 watching-dot.8m-proxy-inventory.exe|5F57F4F32B01D0FCD80D9E61758510D60B49731E2BEDBC4A1FEB0F2AE6257BBC|
|WD-Joint-Web-8MiB-compat.zip，67 项，待嵌入程序|EA688F6546D3C8AB0360B8806A66092AED825EF92528A77EE256EB30A695DD56|
|WD-0.7.2-v25-arm64-unsigned.apk|4385DD6B6A362C264205FC613ADC897CE325F67FC2A364221F3914FE48BD6F55|

## Web 复现

1. 取 WD-Attachment8MiB-20261220/web 的独立副本，含原 dist（Tailwind 扫描依赖）、public、src、Vite 配置和锁定依赖。仅在构建进程使用已授权 Build-Relative.ps1 中两个设备配置。tsc --noEmit 后执行 vite build --base=./ --outDir 指向全新外部目录。改前 8 个文件 SHA-256 逐一等于 web-merged-dist，且全部存在于 rust-bundle/web-react。旧设计包缺少 8 MiB 边界、代理清单及设备工具后续改动，不能降级。
2. 在此正式源码副本中对 web-8m.patch 先 git apply --check 再 git apply。修改导航、图表样式、品牌及确认反馈组件，含代理撤销和屏幕读取的确认视图。保留原业务及模板标记。重新类型检查，运行 node --experimental-strip-types --test "src/*.test.ts" 和上步构建。40 项通过，含 8388608 字节接受和再增 1 字节拒绝。使用 node stage.cjs 旧版web-react路径 新版dist路径 全新输出目录 保留历史资源，检查碰撞。最终 ZIP 的 67 个文件与 bundle-final/web-react 逐项一致。
3. 安装 playwright-core 和 Edge 后，使用 node preview.cjs 旧版dist路径 新版兼容目录 已存在截图目录。浏览器拦截全部请求，用模拟模板字段、32 行服务和 60 个采样点，无生产写入。390 宽改前及改后、1280 桌面、390 深色与 320 深色减弱动态，各滚动 60 帧，P95 均为 13.4ms，超过 25ms 为 0，横向溢出 0。侧栏 220ms，减弱动态约 0.01ms，静止后动画数 0。仅普通窄屏底栏使用背景模糊。修复滚动菜单遮挡和窄屏图表标签重叠。短测不代表真实网络性能。
4. 正式切换依赖 Windows bundled-web。隔离工程 bundle-final 复制归档 Rust 源、原 desktop-react、Cargo.lock 和上述兼容目录。WD_WEB_RELEASE_DIR 指向隔离 flutter-preview。沿用原工具链和离线依赖，运行 cargo build --release --locked --offline --features bundled-web。在当前 Windows 身份下 Cargo 创建 target/release/.cargo-build-lock 报 OS error 5，更换独立目标目录也受拒。需使用获准的原构建环境重新编译，不可直接运行兼具生产切换功能的脚本。待核验嵌入文件、模板注入、真实鉴权和历史页面，记录新 EXE 哈希。不得用 ZIP 直接替换在线目录。

## Android

按 [v24 构建记录](../visual-release-v24.zh-CN.md) 从完整视觉工程复制到 D:\WDj25。在此视觉副本根目录 git apply --check 再 git apply 本目录 android-v25.patch，将 wdParallel 的 versionName、versionCode 提至 0.7.2 和 25，并接入下列确认与反馈规则，保留 dev.watchingdot.wd_android.react、原升级组件和正式网络配置。发布前重新确认 25 未被其他候选占用。tsc、36 项测试、ARM64 Release 及 zipalign -c -P 16 4 通过。权限列表与 v24 相同，原生源码一致。相对上一轮同包名未签视觉候选，490 个条目中 JS 包、Manifest、classes.dex、baseline.prof 和两个原生库变化。两个库去掉 GNU build ID 后一致。未声称 DEX 逐字节相同。

原签署入口在 WD-Android-React-071-20261220/Sign-WD-React-Parallel-24.ps1。须在签署人的原 Windows 环境以受保护流程核准 v25 输入输出路径，勿直接复用硬编码 v24 入口。依赖 %LOCALAPPDATA%\WatchingDot-WDAndroid-Signing 下 first-release.p12 与 local-signing-user.dpapi。本轮仅确认路径存在，未读取签名材料、未签署。签后 apksigner verify --verbose --print-certs 须通过 v2/v3，证书 SHA-256 必须等于 fba5fa2371fffce9b90b036fd5ffa87a14d0f5e51b5a90105af5afc2a82cdcd5。复核包名、版本、对齐及签名外条目，记录签后哈希。离线 QA 包不参加发布。

## 联合发布与回退

- 两端都通过前禁止切流。等待 Dot 独立确认后台通知、升级保留数据和权限；验证新旧客户端各自对新旧后端的聊天、8 MiB 边界、附件、设备菜单和代理管理。上述真实联调未在本轮执行。准备原 EXE、数据备份及已核准的安卓回退包，任何检查失败均暂停。
- 同一次批准的维护窗口中先确认正式签名安卓升级及旧后端兼容，再切换已核验的新 Windows 程序。不得预先单发 Web。随即复核外部入口、资源缓存、会话、通知和消息；若安卓未通过则保持 Web 原状。
- Web 回退用核对过哈希的原 EXE 和原配置，按原发布流程恢复并确认健康。本变更不要求数据库回退。安卓回退使用原 v24 业务源码以高于已安装版本的版本号重新构建，并由同一正式证书签署后覆盖升级。禁止清数据、卸载或强制降级。任一端异常时冻结另一端操作并验证兼容性。

[桌面](new1280.png) · [桌面收起](new1280-toggle.png) · [手机](new390.png) · [侧栏](new390-toggle.png) · [深色减弱动态](new320-dark.png) · [图表末行](new320-dark-end.png)

## 组件选择与逐项验收

先判断是否必须选择。需要确认时按影响范围和复杂度分层。仅告知时按是否需要处理、信息长度和持续时间选择。所有失败、必要步骤和确认均不得只用 Tooltip、Toast 或 Snackbar 表达。继续使用现有 React、Radix 与 RN 原生能力，未新增依赖。

- [x] Web Modal。停止或重启会中断服务，按 Enter 打开，Escape 取消前后均无提交，确认后仅一次模拟请求。
- [x] Web ConfirmModal（现有 Radix AlertDialog）。撤销 Key 影响客户端，读取设备屏幕涉及隐私，需明确后果和确认。仅代码与类型核验，未执行真实操作。
- [ ] Web Popconfirm。仅移除可恢复的挂载登记且不删文件，用就地确认保留上下文。已实现并编译，真实挂载交互未验。
- [x] Web Alert。模拟服务 503 需要处理，超过 4.1 秒仍常驻，直到重试。尚未确认实际状态的媒体命令保留内联回执。
- [x] Web Tooltip。侧栏展开或收起是补充说明，鼠标悬停与 Tab 均可触发，Escape 可关闭，按钮另有可访问名称。
- [x] Web Toast。仅已确认完成的服务操作需要短暂回执，3.2 秒后消失，不挡点击。使用 node feedback-test.cjs 兼容目录 截图目录 复验；所有请求均在隔离浏览器中模拟。
- [x] Android Modal。关闭 WD 会停止同步，调用原生 Alert.alert，确认前开关不变，确认后才调用原有接口。开启沿用直接动作。
- [x] Android 内联 Alert。发送失败保留草稿和重试信息，模拟计时 4 秒后仍存在。设置页补齐回执显示。
- [x] Android 触屏说明。无 hover，通过有可访问名称的说明键就地展开和收起；未授权状态直接显示。需要简单选择时优先就地或轻量系统确认，未引入额外流程。
- [x] Android Snackbar。明确成功的发送、保存、刷新和开关操作只需低打扰反馈，3.2 秒后清除。发送成功但未落盘等例外仍保留内联提示。模拟计时覆盖发送成功。
- [ ] 真机 Modal、Alert、Snackbar。需在独立验收阶段确认触屏焦点、键盘、旋转与后退键，未在本轮连接手机。

[危险操作确认示例](confirm.png)

