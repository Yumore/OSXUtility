# 2026-10-15 中间栏拖拽修复日志

## 变更记录

- 定位到搜索、已安装、更新页面均使用固定宽度 `HStack` 和不可交互的 `Rectangle` 分隔线。
- 替换为 SwiftUI 原生 `HSplitView`，由系统提供横向拖拽分隔条。
- 为列表栏和详情栏设置最小宽度，并继续使用 45% 作为初始理想宽度。

## 构建验证

已执行未签名 Release 构建并通过：

```text
xcodebuild -project MacPortsUtility.xcodeproj -scheme MacPortsUtility \
  -configuration Release \
  -derivedDataPath /tmp/MacPortsUtility-release-derived-data \
  CONFIGURATION_BUILD_DIR="$PWD/build/Release" \
  CODE_SIGNING_ALLOWED=NO build
```

结果：`BUILD SUCCEEDED`，已生成更新后的 `build/Release/MacPortsUtility.app`。
