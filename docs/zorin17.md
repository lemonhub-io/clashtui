# Zorin OS 17 安装指南

适用于 amd64 的 Zorin OS 17 Lite 和 Core。下载 [GitHub Release](https://github.com/lemonhub-io/clashtui/releases/latest) 中的 `.deb`，在下载目录安装。

```sh
sudo apt install ./clashtui_0.3.2-2_amd64.deb
```

在应用菜单的「网络」打开 ClashTUI。首次启动可下载并启动 Mihomo。终端安装核心可以执行 `clashtui-setup mihomo` 或 `clashtui-setup sing-box`，然后在 `CoreSrvCtl` 选择核心和 `Start Service`。两个核心默认使用各自的代理端口（7890、2080）和控制端口（9090、9091），仅在本机监听。

GitHub 下载受限时，可以在另一台设备下载并解压核心，然后将二进制文件传到 Zorin。执行 `clashtui-setup mihomo --from ./mihomo` 导入，sing-box 使用同样的参数格式。

配置和订阅位于 `${XDG_CONFIG_HOME:-$HOME/.config}/clashtui`，核心和运行配置位于 `~/.local/clashtui`。安装新版 `.deb` 会升级客户端和服务定义，保留用户目录中的核心和配置。已有安装继续读取原来的配置，用户级自定义 unit 优先。用户服务无需 sudo，默认按需启动，TUN 关闭。

## 使用代理

启动核心后，从 ClashTUI 的菜单操作打开「代理终端」，或在终端运行以下命令。代理配置随新进程传递给支持代理环境变量的程序。

```sh
clashtui proxy run -- curl https://example.com
```

XFCE 下运行中的 Chromium 系浏览器沿用启动时的环境。需要一个单独的 Brave 实例时，可使用独立配置目录。

```sh
clashtui proxy run -- brave-browser --user-data-dir="$HOME/.config/Brave-ClashTUI"
```

## 服务日志

```sh
journalctl --user -u clashtui_mihomo.service -e
# sing-box 使用 clashtui_singbox.service
```

## Actions

[Zorin OS 17 工作流](https://github.com/lemonhub-io/clashtui/actions/workflows/zorin.yml) 使用 Ubuntu 22.04 容器编译 amd64 安装包。PR 和手动构建上传 `.deb` 与 `SHA256SUMS`，推送形如 `zorin-v0.3.2-1` 的标签则发布到 GitHub Release。标签中的 `0.3.2` 对应 Cargo 版本，末尾的 `1` 是 Debian 打包修订号。
