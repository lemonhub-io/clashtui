# Zorin OS 17 安装指南

LemonRoute 提供面向 Zorin OS 17 Lite 和 Core 的 amd64 安装包。从 [GitHub Releases](https://github.com/lemonhub-io/lemonroute/releases/latest) 下载 `.deb`，并在下载目录安装。

```sh
sudo apt install ./lemonroute_*_amd64.deb
```

在应用菜单的「网络」打开 LemonRoute 柠径。在「设置」下载 Mihomo 或 sing-box，在「订阅配置」导入配置并应用，然后回到总览启动代理核心。关闭窗口可保留托盘和核心服务。也可在设置中启用核心用户服务的登录自启。

在「设置」的「外观」中切换浅色和深色。应用会记住上次的选择。

GitHub 下载受限时，可以下载、解压官方核心，在设置中选择「导入核心」，或执行下列命令。

```sh
lemonroute-setup mihomo --from ./mihomo
lemonroute-setup sing-box --from ./sing-box
```

从 ClashTUI 的 Zorin 安装包升级时，apt 会用 LemonRoute 替换旧包，已有订阅、模板、二进制和覆盖配置继续从原目录读取。全新安装使用 `${XDG_CONFIG_HOME:-$HOME/.config}/lemonroute` 和 `~/.local/lemonroute`。Mihomo 默认代理端口为 7890，sing-box 为 2080。核心控制接口默认分别监听 9090 和 9091，地址均为本机环回地址。

Zorin Lite 的 XFCE 代理终端使用独立终端进程，代理环境随其子进程传递。在「设置」的「网络接管」调整系统代理和 TUN。系统代理默认开启，核心启动后写入桌面代理设置，核心退出时恢复此前的设置。它适用于遵循桌面代理的应用。Mihomo 的系统代理通过本机闸门排队。对于 HTTPS，闸门等到隧道收到首字节或达到 6 秒等待上限，再放行下一条连接，以减少浏览器并发建连导致的 AnyTLS 会话超时。核心自己的端口仍是 7890。

在 XFCE 安装了 Brave 时，LemonRoute 会给应用菜单里的 Brave 加上当前系统代理。前面还有别的启动程序时也保留，只把代理参数加在 Brave 上。已打开的 Brave 在切换系统代理后需要完全退出并重新打开。

TUN 默认关闭。开启时需要管理员认证，由单独服务以当前用户身份取得网络管理能力。TUN 用临时运行配置接管系统路由，保留订阅原文件。关闭时会恢复普通用户服务。

总览只统计经过核心的流量。使用「测试代理」访问测试地址，或打开「代理终端」让新启动的程序使用本地代理。

```sh
lemonroute proxy run -- curl https://example.com
```

「连接监控」可查看服务日志。新安装的 Mihomo 对应 `journalctl --user -u lemonroute_mihomo.service`，从 ClashTUI 升级的安装继续使用原用户服务名。

## 开发和发布

开发依赖见 [Tauri 2 系统要求](https://v2.tauri.app/start/prerequisites/)。在 Ubuntu 22.04 或 Zorin OS 17 上使用 Rust stable、Node.js 22 和 WebKitGTK 4.1。

```sh
npm --prefix ui ci
npm --prefix ui run build
cargo build --features custom-protocol
```

[Zorin OS 17 工作流](https://github.com/lemonhub-io/lemonroute/actions/workflows/zorin.yml) 在 Ubuntu 22.04 上编译并打包。PR 和手动构建生成 `.deb` 与 `SHA256SUMS`，推送 `zorin-v<版本>-<修订号>` 时发布到 GitHub Releases。
