---
title: 代码块示例
author: MarkLeaf
tags:
  - markdown
  - 代码
---

# 代码块示例

三个反引号包住的内容就是代码块。在开头的反引号后面写上语言名，就会按这种语言高亮。

## 常见语言

```python
def greet(name: str) -> str:
    return f"Hello, {name}!"

print(greet("MarkLeaf"))
```

```javascript
const samples = ["表格", "代码块", "公式"];
for (const name of samples) {
  console.log(`正在浏览：${name}`);
}
```

```swift
struct Sample {
    let title: String
    let language: String
}

let sample = Sample(title: "代码块", language: "swift")
```

```rust
fn main() {
    let samples = vec!["表格", "代码块", "公式"];
    for name in &samples {
        println!("正在浏览：{name}");
    }
}
```

## 其他语言

除了上面几种，还支持 C、C++、C#、Go、Java、Kotlin、PHP、Ruby、Shell、PowerShell、SQL、HTML、CSS、JSON、YAML、Markdown、LaTeX 和 SystemVerilog。

```sql
SELECT platform, default_format
FROM export_targets
WHERE enabled = 1
ORDER BY platform;
```

## 插入与切换

选中一段文字后选择「代码块」，会把这段文字变成代码块；光标在代码块里时再选择一次「代码块」，就切换回普通段落。

代码块里的内容不会被当作 Markdown 解析，所以可以放心地写 `#`、`*` 和反引号。
