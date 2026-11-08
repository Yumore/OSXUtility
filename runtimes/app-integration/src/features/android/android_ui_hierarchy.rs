use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader, XmlVersion};
use std::fmt;

const MAX_HIERARCHY_BYTES: usize = 8 * 1024 * 1024;
const MAX_HIERARCHY_NODES: usize = 20_000;
const MAX_HIERARCHY_DEPTH: usize = 64;
const MAX_ATTRIBUTE_CHARS: usize = 4_096;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AndroidScreenSize {
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AndroidUiBounds {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl AndroidUiBounds {
    pub fn within(self, screen: AndroidScreenSize) -> bool {
        self.left >= 0
            && self.top >= 0
            && self.right > self.left
            && self.bottom > self.top
            && self.right <= screen.width as i32
            && self.bottom <= screen.height as i32
    }

    pub fn center(self) -> (i32, i32) {
        (
            self.left + (self.right - self.left) / 2,
            self.top + (self.bottom - self.top) / 2,
        )
    }

    fn parse(value: &str) -> Option<Self> {
        let value = value.strip_prefix('[')?;
        let (left_top, right_bottom) = value.split_once("][")?;
        let right_bottom = right_bottom.strip_suffix(']')?;
        let (left, top) = left_top.split_once(',')?;
        let (right, bottom) = right_bottom.split_once(',')?;
        let bounds = Self {
            left: left.parse().ok()?,
            top: top.parse().ok()?,
            right: right.parse().ok()?,
            bottom: bottom.parse().ok()?,
        };
        (bounds.right >= bounds.left
            && bounds.bottom >= bounds.top
            && bounds.left.unsigned_abs() <= 32_768
            && bounds.top.unsigned_abs() <= 32_768
            && bounds.right.unsigned_abs() <= 32_768
            && bounds.bottom.unsigned_abs() <= 32_768)
            .then_some(bounds)
    }
}

#[derive(Clone, Eq, PartialEq)]
pub struct AndroidUiNode {
    /// Index of the nearest parent `<node>` in `AndroidUiHierarchy::nodes`.
    pub parent_index: Option<usize>,
    pub text: String,
    pub content_description: String,
    pub package_name: String,
    pub resource_id: String,
    pub class_name: String,
    pub bounds: AndroidUiBounds,
    pub checked: bool,
    pub checked_known: bool,
    pub checkable: bool,
    pub enabled: bool,
    pub visible: bool,
    pub clickable: bool,
    pub scrollable: bool,
}

impl fmt::Debug for AndroidUiNode {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AndroidUiNode")
            .field("parent_index", &self.parent_index)
            .field("text", &"<redacted>")
            .field("content_description", &"<redacted>")
            .field("package_name", &"<redacted>")
            .field("resource_id", &"<redacted>")
            .field("class_name", &"<redacted>")
            .field("bounds", &self.bounds)
            .field("checked", &self.checked)
            .field("checked_known", &self.checked_known)
            .field("checkable", &self.checkable)
            .field("enabled", &self.enabled)
            .field("visible", &self.visible)
            .field("clickable", &self.clickable)
            .field("scrollable", &self.scrollable)
            .finish()
    }
}

#[derive(Clone, Eq, PartialEq)]
pub struct AndroidUiHierarchy {
    pub screen: AndroidScreenSize,
    pub nodes: Vec<AndroidUiNode>,
}

impl fmt::Debug for AndroidUiHierarchy {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AndroidUiHierarchy")
            .field("screen", &self.screen)
            .field("node_count", &self.nodes.len())
            .field("nodes", &"<redacted>")
            .finish()
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct AndroidUiHierarchyReader;

impl AndroidUiHierarchyReader {
    pub fn parse(
        &self,
        xml: &str,
        screen: AndroidScreenSize,
    ) -> Result<AndroidUiHierarchy, String> {
        if xml.is_empty() || xml.len() > MAX_HIERARCHY_BYTES {
            return Err("Android 页面结构为空或超过 8 MiB 限制。".to_owned());
        }
        if screen.width == 0
            || screen.height == 0
            || screen.width > 16_384
            || screen.height > 16_384
        {
            return Err("Android 屏幕尺寸超出安全范围。".to_owned());
        }
        let mut reader = Reader::from_str(xml);
        reader.config_mut().trim_text(true);
        let mut buffer = Vec::new();
        let mut depth = 0usize;
        let mut nodes = Vec::new();
        let mut node_stack = Vec::new();
        let mut saw_hierarchy = false;
        loop {
            match reader.read_event_into(&mut buffer) {
                Ok(Event::Start(element)) => {
                    depth = depth.saturating_add(1);
                    if depth > MAX_HIERARCHY_DEPTH {
                        return Err("Android 页面节点嵌套超过安全限制。".to_owned());
                    }
                    if element.name().as_ref() == b"hierarchy" {
                        saw_hierarchy = true;
                    } else if element.name().as_ref() == b"node" {
                        let parent_index = node_stack.last().copied();
                        let index = push_node(&reader, &element, &mut nodes, parent_index)?;
                        node_stack.push(index);
                    }
                }
                Ok(Event::Empty(element)) => {
                    if element.name().as_ref() == b"node" {
                        let parent_index = node_stack.last().copied();
                        push_node(&reader, &element, &mut nodes, parent_index)?;
                    }
                }
                Ok(Event::End(element)) => {
                    if element.name().as_ref() == b"node" && node_stack.pop().is_none() {
                        return Err("Android 页面结构节点层级无效。".to_owned());
                    }
                    depth = depth.saturating_sub(1);
                }
                Ok(Event::Eof) => break,
                Ok(_) => {}
                Err(_) => return Err("Android 页面结构 XML 无效。".to_owned()),
            }
            buffer.clear();
        }
        if depth != 0 || !node_stack.is_empty() {
            return Err("Android 页面结构 XML 未正常结束。".to_owned());
        }
        if !saw_hierarchy || nodes.is_empty() {
            return Err("Android 页面结构缺少 hierarchy 或可操作节点。".to_owned());
        }
        Ok(AndroidUiHierarchy { screen, nodes })
    }
}

fn push_node(
    reader: &Reader<&[u8]>,
    element: &BytesStart<'_>,
    nodes: &mut Vec<AndroidUiNode>,
    parent_index: Option<usize>,
) -> Result<usize, String> {
    if nodes.len() >= MAX_HIERARCHY_NODES {
        return Err("Android 页面节点数量超过 20,000 条安全限制。".to_owned());
    }
    let mut text = String::new();
    let mut content_description = String::new();
    let mut package_name = String::new();
    let mut resource_id = String::new();
    let mut class_name = String::new();
    let mut bounds = None;
    let mut checked = false;
    let mut checked_known = false;
    let mut checkable = false;
    let mut enabled = false;
    let mut visible = false;
    let mut clickable = false;
    let mut scrollable = false;
    for attribute in element.attributes() {
        let attribute = attribute.map_err(|_| "Android 页面节点属性无效。".to_owned())?;
        let value = attribute
            .decoded_and_normalized_value(XmlVersion::default(), reader.decoder())
            .map_err(|_| "Android 页面节点包含无效文本。".to_owned())?;
        if value.chars().count() > MAX_ATTRIBUTE_CHARS {
            return Err("Android 页面节点属性超过长度限制。".to_owned());
        }
        match attribute.key.as_ref() {
            b"text" => text = value.into_owned(),
            b"content-desc" => content_description = value.into_owned(),
            b"package" => package_name = value.into_owned(),
            b"resource-id" => resource_id = value.into_owned(),
            b"class" => class_name = value.into_owned(),
            b"bounds" => bounds = AndroidUiBounds::parse(&value),
            b"checked" => {
                checked_known = value == "true" || value == "false";
                checked = value == "true";
            }
            b"checkable" => checkable = value == "true",
            b"enabled" => enabled = value == "true",
            b"visible-to-user" => visible = value == "true",
            b"clickable" => clickable = value == "true",
            b"scrollable" => scrollable = value == "true",
            _ => {}
        }
    }
    let bounds = bounds.ok_or_else(|| "Android 页面节点缺少有效 bounds。".to_owned())?;
    if parent_index.is_some_and(|index| index >= nodes.len()) {
        return Err("Android 页面结构包含无效的父节点索引。".to_owned());
    }
    let index = nodes.len();
    nodes.push(AndroidUiNode {
        parent_index,
        text,
        content_description,
        package_name,
        resource_id,
        class_name,
        bounds,
        checked,
        checked_known,
        checkable,
        enabled,
        visible,
        clickable,
        scrollable,
    });
    Ok(index)
}

#[cfg(test)]
mod tests {
    use super::{AndroidScreenSize, AndroidUiHierarchyReader};

    #[test]
    fn parses_and_redacts_node_package_name() {
        let hierarchy = AndroidUiHierarchyReader
            .parse(
                r#"<hierarchy><node package="com.android.systemui" text="Clock" resource-id="com.android.systemui:id/clock" class="android.widget.TextView" bounds="[0,0][100,40]" checked="false" checkable="false" enabled="true" visible-to-user="true" clickable="false" scrollable="false" /></hierarchy>"#,
                AndroidScreenSize {
                    width: 100,
                    height: 40,
                },
            )
            .unwrap();

        assert_eq!(hierarchy.nodes[0].package_name, "com.android.systemui");
        let debug = format!("{:?}", hierarchy.nodes[0]);
        assert!(!debug.contains("com.android.systemui"));
        assert!(!debug.contains("Clock"));
    }
}
