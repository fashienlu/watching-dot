# Watching Dot / Astra · Low
依据 Anthropic frontend-design 与 UI UX Pro Max 的 design-system、web、ux、vue 检索。私网值守最常做的是扫视状态并直接打开对应工具。
初稿 [导航][指标卡 × 3 / 卡片网格] 使父子关系分散。改用状态列与分支线，品牌图形取自观察点和轨道。
[导航] [总览  总数 正常 关注   刷新]
       [分组  服务名     状态   常用工具   更多]
       [      └ 子服务   状态   常用工具   更多]
左对齐，窄屏工具换行。纸白 #f6f7f4，墨 #182c33，松绿 #086853，锈红 #ad4125，夜蓝 #10212a。等线与微软雅黑用于中文，Bahnschrift 用于数字和品牌。保留文字状态、低动效、键盘焦点及系统主题。设备、历史、曲线维持正式组件。队列仅在当前页面，刷新丢弃未发出的请求。

## 交付与复验
直接打开 Watching-Dot-Astra.html。离线示例拦截 fetch、表单和链接，CSP 禁止外部连接。模拟数据仅供浏览，无设备画面。正式候选为 dist，保留登录模板与 /console-ui/ 路径。仅 src 为最终源码，生成过程的 adapt.cjs 和 integrate.cjs 不应重复运行。
构建使用 node ../../node_modules/vite/bin/vite.js build，离线单文件使用 node offline.mjs。node qa.mjs dist 进行三宽度双主题验证，node batch-smoke.mjs 检查批量确认、排队和虚拟屏。node bench.mjs 使用相同回环 fixture 和 Edge 禁用缓存，顺序旧新新旧。perf.txt 每行分别为视口、构建、loadEventEnd 毫秒、12 次展开收起至第二帧的中间值毫秒、首屏解码 JS/CSS 字节。加载样本小且含首次冷启动，不能断言速度提升。
前端队列复用 ../src/queue.js 的快照，未引入后台进程。只依据状态中已注册、可控的 C/D 判定范围，未接入目录后端。上线前还需核实实际授权、设备和直播，确认服务清单与父子依赖，以及跨标签页同时操作时的后端串行行为。不得直接用离线演示替换生产。

## Astra Navy
本轮依据 frontend-design 的主体优先原则和 UI UX Pro Max 时间序列、键盘、对比度规则，撤去原绿色主操作。浅色纸面 #f3f5f8、海军蓝 #183f72、正文 #142741；深色背景 #151c27、表层 #202a39。桌面独立数值列，手机值放到对应行内。状态由文字、形状和颜色共同表示。进程按 ID 固定色系，图例可操作，单选突出与隐藏分离。示例数据仅存在于 offline.mjs。
新版检查用 node navy-qa.mjs、node chart-test.mjs、node qa.mjs dist、node batch-smoke.mjs。Edge 单实例测试仅使用离线页面及回环夹具。截图与测试日志见 Astra-*.png、navy.log 和 navy-release.log。发布入口按构建 index.html 引用核算，勿把历史缓存文件计入首屏。
