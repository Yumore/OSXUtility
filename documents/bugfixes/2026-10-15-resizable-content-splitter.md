# 2026-10-15 修复中间栏不能左右拖动

## 问题

搜索、已安装和更新页面使用固定宽度的 `HStack` 来排列列表与详情。两栏之间的 `Rectangle` 仅为视觉分隔线，未提供拖拽行为，导致用户无法调整中间列表栏的宽度。

## 修复方案

将三个页面的固定 `HStack` 和静态分隔线替换为 macOS 原生 `HSplitView`。该组件提供可拖拽的系统分隔条，并保留各栏的最小可用宽度：

- 搜索和已安装页面的列表栏最小宽度为 350pt；
- 更新页面的列表栏最小宽度为 400pt；
- 详情栏最小宽度为 300pt；
- 初始理想宽度仍为内容区域的 45%，以维持原有布局比例。

## 影响范围

- `MacPortsUtility/Views/SearchView.swift`
- `MacPortsUtility/Views/InstalledView.swift`
- `MacPortsUtility/Views/UpdatesView.swift`

## 验证

编译通过后，在三个页面中拖动列表和详情之间的系统分隔条，确认两栏均可左右调整，且不能缩小到低于其最小宽度。
