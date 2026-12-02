---
title: 图表示例
author: MarkLeaf
tags:
  - markdown
  - mermaid
---

# 图表示例

把代码块的语言写成 `mermaid`，里面的内容就会渲染成图表。下面几种是最常用的。

## 流程图

```mermaid
flowchart LR
    A[打开文档] --> B{是 Markdown 吗}
    B -- 是 --> C[可视化编辑]
    B -- 否 --> D[提示不支持]
    C --> E[导出 PDF 或 HTML]
```

## 时序图

```mermaid
sequenceDiagram
    participant 用户
    participant 编辑器
    participant 导出服务
    用户->>编辑器: 选择「导出」
    编辑器->>导出服务: 渲染当前文档
    导出服务-->>编辑器: 返回页面
    编辑器-->>用户: 保存为 PDF
```

## 甘特图

```mermaid
gantt
    title 示例文档的编写进度
    dateFormat YYYY-MM-DD
    section 基础
    基础排版 :done, 2026-11-01, 3d
    列表与任务 :done, 2026-11-04, 2d
    section 进阶
    表格与代码块 :active, 2026-11-06, 3d
    公式与图表 :2026-11-09, 4d
```

## 饼图

```mermaid
pie title 各平台用户占比
    "macOS" : 45
    "Windows" : 40
    "Linux" : 15
```

## 编辑图表

图表渲染后不显示原始写法。需要修改时，从右键菜单选择「查看图表源码」，改完再切换回去；也可以选择「将图表另存为图片」单独保存。

如果图表没有渲染，检查一下代码块的语言是否写成了 `mermaid`，以及语法是否完整。
