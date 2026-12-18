# Big 控制台前端选型与维护

- Grafana：React / TypeScript，成熟运维控制台范例。https://github.com/grafana/grafana/blob/main/AGENTS.md
- Ant Design Pro：React 与企业后台组件。https://ant.design/docs/react/introduce/
- Vue Vben Admin：Vue 3 与 Vite 的后台模板，说明 Vue 同样适合管理后台。https://github.com/vbenjs/vue-vben-admin
- AI 生成：v0 默认 Next.js 和 shadcn/ui；Lovable 2026 年 5 月开始的新项目使用 React 的 TanStack Start。https://v0.app/docs/full-stack-apps https://v0.app/docs/screenshots https://lovable.dev/blog/building-apps-using-tanstack-start
- 这些是项目与产品默认设置的样本，不等于 AI 生成框架的市场份额。

Big 保留 Vue 3、Element Plus、Vite 和 ECharts；前端静态构建，不加 Web 服务或全局 Skill。服务清单按业务分组，父子由原有 parentId 保持，不从视觉分组推导操作权限。新增服务可默认进入接收与集成，或在前端 groupKey 处明确归类。服务能力由对应组件渲染，详情抽屉与资源曲线继续按需加载。所有动作继续使用原服务器鉴权、表单令牌和固定服务接口。

发布：先在独立输出目录构建并运行测试；备份当前 index；先复制带内容哈希的 assets，再替换 index；仅重启控制台自身任务使其重新加载 HTML。不得重启受管理服务。
## Watching Dot 外观
- 总览、资源和历史共用浅色/深色/跟随系统；选择只保存在当前浏览器，不上传。
- 切换主题不会影响监控、录屏、推流、APP 或采样；图表动态换色。
- 桌面鼠标悬停、按钮按压、键盘可见焦点、窄屏滚动和减少动态效果走同一套样式。

## Flip 2 按需工具
- 仅 Big 上既有 ADB 通道和登记过的 MIX Flip 2。入口在左侧导航，独立于常驻服务开关与历史。
- 文件页只读，无自动扫描；允许手动访问下载、文档和图片，手机应用私有目录不暴露。
- 诊断页仅提供固定只读命令，不把 Windows 或 Android 的通用终端开放给局域网。
- 只在用户操作时建立短时虚拟屏；独立应用空间不搬动主屏任务。主屏从未默认授权，涵盖前台可见提示、60 秒租约、关闭页时撤销；锁屏和 Android 的截图约束继续生效。
- 继续使用现有 Big HTTPS / 私网、登录和表单令牌。不会为 Flip 工具另外开对外监听。

## 录屏直播
录屏卡片的「录屏直播」独立于录像和回放停止/启动。Big 专用接收只监听 127.0.0.1，两路 HTTP/RTMP 不向局域网单独开放。浏览器只能从 Watching Dot 本身的 HTTPS 和现有管理员会话读取视频与 AAC；控制请求使用原表单令牌。转封装无观众时回收，不另存直播，也不做再次编码。用户停止直播的状态保留，重启不会擅自打开。

## 电视与设备文件传输

观看控制台内新增「电视」，以已登记的雷鸟 75S68A（Android TV 11）为固定 ADB 对象。ADB 提供只读诊断，主屏遥控需单独开启 90 秒，切页和失焦时撤销；没有电视虚拟屏。遥控器的方向、主页、音量等是固定 Android 键位；画面可手动读取或在授予主屏权限后明确启动短时刷新，不保存画面。

电视和 Flip 2 共用「文件传输」。只开放共享的下载、文档、图片，单文件 16 MiB，支持下载、上传、显式替换、新建文件夹和重命名，不提供删除。后端校验真实设备、目录、普通文件和表单令牌，不开放任意设备或命令。

资源曲线把持续低占用的 CPU/内存进程合并为「其他」，可展开成员；录屏与监控主进程，以及明显峰值独立显示，GPU 视频引擎不合并。缺测不用零补齐。
