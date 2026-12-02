---
title: 公式示例
author: MarkLeaf
tags:
  - markdown
  - 公式
---

# 公式示例

公式用 LaTeX 语法书写，渲染后就是排版好的数学表达式。

## 行内公式

一对美元符号包住的内容是行内公式，会和正文排在同一行。比如质能方程 $E = mc^2$，勾股定理 $a^2 + b^2 = c^2$，以及求和 $\sum_{i=1}^{n} i = \frac{n(n+1)}{2}$。

## 段间公式

单独成行的公式用两对美元符号，会居中显示：

$$
\int_{-\infty}^{\infty} e^{-x^2} \, dx = \sqrt{\pi}
$$

$$
f(x) = \frac{1}{\sqrt{2\pi\sigma^2}} \exp\left(-\frac{(x-\mu)^2}{2\sigma^2}\right)
$$

## 矩阵与多行

$$
A = \begin{pmatrix} a & b \\ c & d \end{pmatrix}, \quad \det A = ad - bc
$$

$$
\begin{aligned}
(x + y)^2 &= x^2 + 2xy + y^2 \\
(x - y)^2 &= x^2 - 2xy + y^2
\end{aligned}
$$

## 公式编号

段间公式可以编号。光标放在公式上，从右键菜单选择「公式编号…」；编号会显示在公式右侧，交叉引用时用得上。

## 查看源码

公式渲染后不显示原始写法。需要修改时，从右键菜单选择「查看公式源码」，会切回 LaTeX 文本；改完再切换回去就重新渲染。
