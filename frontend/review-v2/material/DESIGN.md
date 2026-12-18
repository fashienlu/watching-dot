# Watching Dot · Material 3 独立实验
先评估整套应用。Creative Tim Vuetify Material Dashboard 的 package.json 仍依赖 Vuetify ^2.2.11，旧一代 Material 组件无法保留当前 Vue 3 运行时。原炭黑版是本机真实业务模板，复用其鉴权、设备、通知、状态树、操作队列和按需加载分支。
组件层采用 mdui 2.1.5 原生 Web Components 的 M3 应用栏、导航栏、侧轨、分段选择与按钮。按需注册，不加载外部图标字体。MIT，npm 发布 2026-07-14，包解压 5.09 MB。Google Material Web 2.5.0 是 Apache-2.0 的真 M3，但上游明确维护模式。Vuetify 4.4.0 MIT 仍有更新，解压 55.3 MB，与当前 Element 业务表单并存需第二套 Vue 组件运行时配置。包解压大小不代表浏览器下载量。维持 Vue、Vite 与 ECharts。
[桌面侧轨] [应用栏 / 当前页 / 刷新 / 主题 / 退出]
           [可筛选状态总数] [搜索 / 批量]
           [父子列表 / 状态 / 数据 / 行内动作]
[手机应用栏] [筛选] [列表] [底部总览 曲线 历史 设备]
第一稿考虑通用仪表卡，复核后去掉重复的统计和筛选，改成同一分段控件。深色 #101010 / #181818 / #303030，浅色 #f2f5fa / #ffffff / #dce8ff。Segoe UI Variable、微软雅黑，数字等宽。优先状态清单，选中用形状和文字，避免纯颜色反馈。
来源 https://github.com/creativetimofficial/vuetify-material-dashboard/blob/master/package.json
https://github.com/zdhxiong/mdui/tree/v2
https://www.mdui.org/en/docs/2/components/navigation-rail
https://github.com/material-components/material-web
https://github.com/vuetifyjs/vuetify

## Final isolated verification
Use parent frontend dependencies and local npm ci --ignore-scripts. Build with node ../../node_modules/vite/bin/vite.js build then node offline.mjs. Source is src, not the one-off shell.cjs generator. Run serially: node qa.mjs, node more.mjs dist, node compare.mjs > perf.log, node summarize.cjs. Use UTF-8 for logs.
Edge file fixture 320/390/1440 light and dark. Production CSP mock at 320/1440 includes pointer navigation, 3→5%, GPU, Enter, device routes and bulk cancel. No live actions. D QA profiles & test Edge processes remaining: 0.
Medians after warmup, four rounds per version in each viewport, cache off, same mock. Charcoal → Material: initial JS+CSS 939542 → 844508 decoded bytes. 390 load event 103.25 → 114 ms, WebDAV click to second frame 26.60 → 26.65 ms, main thread 1.57 → 1.55 ms/action. 1440 load 100.3 → 111.6 ms, click 26.65 → 26.65 ms, main thread 1.73 → 1.78 ms/action. Small sample, not system CPU or actual phone results.
