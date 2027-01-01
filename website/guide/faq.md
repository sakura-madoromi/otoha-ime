---
title: 常见问题与排障
description: 解答 Fcitx5 找不到插件、没有候选词、QQ/Electron 窗口前文偏题、回滚模型与关闭 Studio 等常见问题。
---

# 常见问题与排障

## Linux 装完后在 Fcitx5 里找不到「Otoha（音羽）」

按顺序检查四项：

1. 确认系统里的 Fcitx5 是 `5.1` 及以上版本（运行 `fcitx5 --version`）。
2. 让 Fcitx5 重新扫描插件：X11 下运行 `fcitx5 -r -d`；KDE Wayland 下在系统设置「虚拟键盘」重新选中 Fcitx5 或注销重登。
3. 如果安装时用了 `--no-sudo`，需要注销并重新登录一次桌面会话，让新的插件路径生效。
4. 在终端运行体检命令确认后台服务是否正常：

```bash
otohactl status
otohactl doctor
```

## 打字时没有中文候选，或提示未加载模型

官方安装包与安装脚本都自带默认模型。如果你手动清过模型目录，只需通过下面任一方式重新加载，无需重启输入法：

- 在 **Otoha Studio → 推理引擎** 点击下载并启用推荐模型，或导入本地 `.omp` 文件；
- 在终端运行：

```bash
otohactl model import path/to/model.omp --switch
```

## 为什么在 KDE Wayland 下的微信等 Qt 软件里变成简陋白框、没有神经下划线

现象通常是：在 Chrome、终端等软件里能正常看到圆角 Fluent 2 候选框与神经预测下划线，但在微信（Linux 原生 Qt6 版）等软件里却变成白底直角简陋弹窗，且没有神经下划线、上下文联想也和其它软件不一致。

**原因**：系统环境变量（常见于 `/etc/environment`）里残留了旧式 `QT_IM_MODULE=fcitx`。即使你已经配了 `QT_IM_MODULES=wayland;fcitx`，单数的 `QT_IM_MODULE` 优先级更高，会把微信强行切进 Fcitx5 的 D-Bus 旧通道；在 Wayland 下该通道会启用客户端自绘弹窗（`ClientSideInputPanel`），直接绕过 Otoha 的 Fluent 2 候选框、丢弃候选词下划线格式，并且拿不到输入框的 `SurroundingText` 前文。运行 `otohactl doctor` 若看到 `linux_wayland_im_env` 告警即可确认。

**快速验证**（先彻底退出微信，再在终端启动测试）：

```bash
env -u QT_IM_MODULE /opt/wechat/wechat &
```

验证正常后，按需二选一做永久修复：

- **方案 1（全局推荐，符合 KDE Plasma 6 Wayland 与 Fcitx5 官方配置）**：编辑 `/etc/environment`，**删掉 `QT_IM_MODULE=fcitx` 这一行**，保留 `QT_IM_MODULES=wayland;fcitx` 与 `XMODIFIERS=@im=fcitx`，注销重登生效。若本机有极少数老旧 Qt5 软件因此无法输入中文，仅对那些软件单独设置 `QT_IM_MODULE=fcitx` 即可。
- **方案 2（最小范围，仅改微信启动器）**：不动全局环境变量，只覆写当前用户的微信桌面入口并重启微信：

```bash
cp /usr/share/applications/wechat.desktop ~/.local/share/applications/wechat.desktop
sed -i 's|^Exec=/opt/wechat/wechat|Exec=env -u QT_IM_MODULE /opt/wechat/wechat|' ~/.local/share/applications/wechat.desktop
```

## 为什么在 QQ 或部分 Electron 软件里上下文偶尔不准

部分软件（尤其是一些 Electron 应用和自绘输入框）不会把光标前面已有的文字提供给输入法框架。在这些窗口里，Otoha 只能靠记住你刚才打过的句子来判断语境。

如果你在两个不同话题的聊天窗口间快速切换，或者用鼠标点到句子中间修改，旧语境可能会残留。遇到明显偏题时：

- 按 `Esc` 取消当前输入再继续，或者连续两次不选首选后，输入法会自动暂时回落到不看前文的模式；
- 在不想留任何前文或学习记录的窗口，可以临时开启无痕隐私模式（`otohactl privacy on`）。

## 如何回滚到旧模型，或防止自动更新覆盖自己选的模型

- **回滚**：刚更新完觉得手感不适应，在 **Otoha Studio → 推理引擎** 顶部点「回滚至上一模型」，或运行 `otohactl model rollback`。
- **防覆盖锁定**：只要你手动切换到了其他模型，系统就会自动锁定你的选择，后台更新不会再覆盖它；想重新跟随官方默认时，取消锁定或运行 `otohactl model unpin`。

## 笔记本或低内存设备选哪个模型

日常推荐随包内置的 **Otoha V2 Flash 1217**（约 `55 MB`、峰值内存约 `111 MB`，普通 CPU 响应约 `2.79 ms`）；内存充裕且希望长句更准，可选旗舰 **Otoha V2 Pro 1215**（约 `94 MB`、峰值内存约 `190 MB`）。详见 [模型选型与官方 .omp 卡](/models/catalog)。

## 关掉 Otoha Studio 窗口后，还能正常打字和检查更新吗

可以。打字引擎和定时更新检测都在后台服务里运行，不需要一直开着图形界面。关掉 Studio 窗口默认直接退出界面进程、释放内存，不影响正常打字；如果你习惯让它常驻托盘，可以在「手感与隐私」中打开。
