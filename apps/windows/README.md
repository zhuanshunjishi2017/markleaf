# MarkLeaf for Windows

Windows 版使用 .NET 10、WinForms 和 WebView2，支持 x64 和 ARM64。请安装对应架构的 .NET 10 SDK 和 WebView2 Runtime。仓库根目录的 [global.json](../../global.json) 指定 SDK 版本。

## 开发与测试

在仓库根目录打开 PowerShell，先构建共享编辑器，再运行桌面程序。

```powershell
corepack pnpm install:editor-web
corepack pnpm build:editor-web
dotnet run --project apps/windows/MarkLeaf/MarkLeaf.csproj
```

默认目标为 x64。ARM64 设备可在上面的 `dotnet run` 命令末尾加上 `-r win-arm64`。运行测试时使用与目标设备匹配的架构。

```powershell
dotnet test apps/windows/tests/MarkLeaf.Tests/MarkLeaf.Tests.csproj
```

也可以在 Visual Studio 中打开 [MarkLeaf.slnx](../../MarkLeaf.slnx)。应用和测试项目共用本目录的 MSBuild 配置，构建号取自 Git 提交数。

## 安装与打包

- [setup](setup/) 包含 Inno Setup 安装器和发布脚本。未安装 .NET 桌面运行时的设备可选用 `with-runtime` 包。
- 升级时请保持架构和运行时类型一致。精简版安装器发现目标目录包含 `hostfxr.dll` 或 `MarkLeaf.self-contained` 时，请改用带运行时的安装器，或将精简版装到空目录。
- Microsoft Store 使用 MSIX 包，详见 [MSIX 构建与签名](msix/README.md)。
