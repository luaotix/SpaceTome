//! The read-only pages share geometry for painting, scrolling and hit testing.
//! No filesystem or service calls from paint or pointer handling.
use super::*;
use crate::clip::{files::MAX_PATHS, original::ENCODINGS, transfer::timestamp};

enum Row {
    Heading(&'static str),
    Formats,
    Text(String),
    Value(&'static str, String),
    Example(String),
    Meter(&'static str, Option<Budget>),
    Protection(&'static str, &'static str, &'static str),
    Manage,
}

impl Row {
    fn height(&self, w: i32, size: i32) -> i32 {
        match self {
            Self::Heading(_) => 52,
            Self::Formats => ENCODINGS.len().div_ceil(4) as i32 * 32 + 12,
            Self::Text(t) => {
                // Reserve a little room for line breaks before punctuation.
                let units = t
                    .chars()
                    .map(|c| if c.is_ascii() { 7 } else { 10 })
                    .sum::<usize>();
                let n = ((w - 10) / size).max(1) as usize * 10;
                (size + 9) * units.div_ceil(n) as i32 + 7
            }
            Self::Value(..) | Self::Protection(..) => 36,
            Self::Example(_) => 42,
            Self::Meter(..) => 94,
            Self::Manage => 52,
        }
    }
}
fn mib(v: u32) -> String {
    if v >= 1024 && v % 1024 == 0 {
        format!("{} GiB", grouped(v / 1024))
    } else {
        format!("{} MiB", grouped(v))
    }
}

impl State {
    fn info_rows(&self) -> Vec<Row> {
        use Row::*;
        if self.prefs.section == Section::Images {
            return vec![
                Heading("支持的图片格式"),
                Formats,
                Text("剪藏也能记录 Windows 原生位图。有些软件复制时只提供静态画面，这时剪藏只能保存静态图。".into()),
                Heading("动图预览"),
                Text("GIF、动态 WebP 和 APNG 仅在预览时播放，列表显示静态缩略图。复制、粘贴和导出时保留原始动图。".into()),
                Text("动态 AVIF 保留原件，暂不播放动画。".into()),
                Heading("图片收录限制"),
                Value("单个本地图片文件", mib((MAX_IMAGE_FILE >> 20) as u32)),
                Value("单张图片像素", format!("{} 万", grouped(MAX_PIXELS / 10_000))),
                Value("图片单边长度", format!("{} 像素", grouped(MAX_SIDE))),
                Value("单次复制读取图片", format!("最多 {MAX_PHOTOS} 张候选图片")),
                Text("超限时可能只记录路径。剪藏不会主动读取网络文件或下载云端文件。".into()),
                Heading("保存与导出"),
                Text("优先使用来源提供的原名和格式。文件扩展名与实际格式不符时，只修正扩展名。".into()),
                Text("原名缺失、无效或重名时，按首次收录时间命名。同秒重名再加序号，不覆盖已有文件。".into()),
                Example(format!("{}.webp",timestamp(self.prefs.sample_stamp))),
                Text("单独复制和粘贴 Windows 原生位图时保留原位图。只有来源未提供图片文件且需要写入文件时，才将位图保存为无损 PNG。".into()),
                Text("多选复制时无法内嵌 Windows 原生位图，请单独复制或拖放。".into()),
                Text("有的软件不接受原格式，或会自行转换图片。无法粘贴时，可以尝试拖放或导出。".into()),
            ];
        }
        let data = self.prefs.storage.as_ref();
        let size = data.map(|v| bytes(v.disk as i64)).unwrap_or_else(|| {
            if self.prefs.loading {
                "正在读取…"
            } else {
                "暂时无法读取"
            }
            .into()
        });
        let scope = match data.map(|v| v.backup) {
            Some(Some((true, true))) => "文匣及分组、普通历史与独立存储",
            Some(Some((true, false))) => "文匣及分组",
            Some(Some((false, true))) => "普通历史与独立存储",
            Some(Some((false, false))) => "未启用剪藏备份",
            Some(None) => "未启用资料保护",
            None if self.prefs.loading => "正在读取…",
            None => "暂时无法读取",
        };
        let active = if data.and_then(|s| s.backup).is_some_and(|(a, b)| a || b) {
            format!("当前备份范围为{scope}。")
        } else {
            format!("备份范围  ·  {scope}")
        };
        vec![
            Heading("历史容量"),
            Meter("图片历史", data.map(|v| v.images)),
            Meter("文字历史", data.map(|v| v.text)),
            Value("剪藏数据库占用", size),
            Text("上方容量只统计可自动清理的历史。磁盘占用还包括文匣、独立存储、索引和数据库日志等，清理后可能不会立即变小。".into()),
            Manage,
            Heading("记录范围"),
            Value("单条文字正文", mib((MAX_TEXT >> 20) as u32)),
            Value("单条原始格式合计", mib((MAX_CONTENT >> 20) as u32)),
            Value("单次复制文件路径", format!("{} 项", grouped(MAX_PATHS))),
            Value("多选复制内嵌内容", mib((HTML_LIMIT >> 20) as u32)),
            Heading("自动清理与备份"),
            Text("达到容量上限后，从历史末尾开始清理。手动排序会改变清理顺序。".into()),
            Protection("内容", "自动清理", "默认备份"),
            Protection("普通历史", "参与", "否"),
            Protection("文匣及其分组", "不参与", "是"),
            Protection("独立存储", "不参与", "否"),
            Text(active),
            Heading("隐私与资料"),
            Text("剪藏内容保存在本机，未另外加密。删除记录不会删除原文件。".into()),
            Text("普通文件只记录路径，移动或删除后可能无法使用。已独立保存的图片不依赖原文件。".into()),
            Text("暂停记录和关闭剪贴板统计是两个独立操作。可在「应用范围」中管理排除规则。".into()),
        ]
    }
    pub(in crate::clip::ui) fn info_limit(&self) -> i32 {
        let w = self.w - self.sides().0 - 56;
        let total: i32 = self
            .info_rows()
            .iter()
            .map(|r| r.height(w, self.style.size(13)))
            .sum();
        (total + 28 - (self.h - 60 - FOOTER)).max(0)
    }
    pub(super) fn paint_info(&self, c: &mut Canvas, a: i32) {
        let (x, w, bottom) = (a + 26, self.w - a - 56, self.h - FOOTER);
        let old = c.clip(B(a, 60, self.w - a, bottom - 60));
        let mut top = 66 - self.prefs.offset.min(self.info_limit());
        for row in self.info_rows() {
            if top >= bottom {
                break;
            }
            let h = row.height(w, self.style.size(13));
            let y = top;
            top += h;
            if top <= 60 {
                continue;
            }
            match row {
                Row::Heading(title) => {
                    c.rect(B(x, y + 19, 3, 17), TEAL, 1);
                    c.text(B(x + 13, y + 3, w - 13, h - 3), title, 16, INK, true);
                }
                Row::Formats => {
                    // Keep the aliases together even in a narrow pane.
                    // The four aligned columns are labels, without hit areas.
                    c.rect(B(x, y, w, h - 10), LIGHT, 8);
                    for (index, f) in ENCODINGS.iter().enumerate() {
                        let title = match f.format {
                            image::ImageFormat::Jpeg => "JPEG / JPG",
                            image::ImageFormat::Tiff => "TIFF / TIF",
                            _ => f.label,
                        };
                        let col = index as i32 % 4;
                        let row = index as i32 / 4;
                        c.fit(
                            B(x + col * w / 4 + 4, y + row * 32 + 1, w / 4 - 8, 32),
                            title,
                            13,
                            INK,
                            true,
                            DT_CENTER,
                        );
                    }
                }
                Row::Text(t) => c.paragraph(B(x, y + 3, w, h - 3), &t, 13, MUTED),
                Row::Value(label, value) => {
                    c.text(B(x, y, w / 2, h), label, 14, INK, false);
                    c.fit(
                        B(x + w / 2, y, w - w / 2, h),
                        &value,
                        14,
                        TEAL,
                        false,
                        DT_RIGHT,
                    );
                }
                Row::Example(sample) => {
                    c.rect(B(x, y, w, h - 6), LIGHT, 8);
                    c.fit(
                        B(x + 11, y, w - 22, h - 6),
                        &sample,
                        14,
                        TEAL,
                        false,
                        DT_LEFT,
                    );
                }
                Row::Meter(label, budget) => {
                    let (value, note, fill) = match budget {
                        Some(Budget {
                            used,
                            limit: Some((limit, amount)),
                        }) => (
                            format!("{} / {}", bytes(used as i64), mib(limit)),
                            format!("达到上限后，每次清理约 {}", mib(amount)),
                            (used as f64 / (u64::from(limit) << 20) as f64).min(1.),
                        ),
                        Some(b) => (
                            format!("{} / 不限", bytes(b.used as i64)),
                            "未设置容量上限".into(),
                            0.,
                        ),
                        None => (
                            (if self.prefs.loading {
                                "正在读取…"
                            } else {
                                "暂时无法读取"
                            })
                            .into(),
                            String::new(),
                            0.,
                        ),
                    };
                    c.text(B(x, y, 105, 30), label, 14, INK, true);
                    c.fit(
                        B(x + 108, y, w - 108, 30),
                        &value,
                        14,
                        TEAL,
                        false,
                        DT_RIGHT,
                    );
                    c.rect(B(x, y + 37, w, 7), RULE, 4);
                    if fill > 0. {
                        c.rect(
                            B(x, y + 37, ((w as f64 * fill).round() as i32).max(3), 7),
                            TEAL,
                            4,
                        );
                    }
                    c.text(B(x, y + 49, w, 30), &note, 13, MUTED, false);
                }
                Row::Protection(label, cleanup, backup) => {
                    let heading = label == "内容";
                    if heading {
                        c.rect(B(x, y, w, h), LIGHT, 7);
                    }
                    let tone = if heading { MUTED } else { INK };
                    c.text(B(x + 9, y, w / 2 - 9, h), label, 13, tone, heading);
                    for (i, t) in [cleanup, backup].iter().enumerate() {
                        c.center(
                            B(x + w / 2 + i as i32 * w / 4, y, w / 4, h),
                            t,
                            13,
                            tone,
                            heading,
                        );
                    }
                }
                Row::Manage => {
                    let width = (self.style.size(14) * 9 + 40).max(184);
                    let area = B(x + w - width, y + 6, width, 38);
                    c.button(area, Op::ManageStorage, "管理容量与备份  →", false);
                    if let Some((hit, _)) = c.hits.last_mut() {
                        let start = area.1.max(60);
                        *hit = B(
                            area.0,
                            start,
                            area.2,
                            ((area.1 + area.3).min(bottom) - start).max(0),
                        );
                    }
                }
            }
        }
        c.unclip(old);
        c.scrollbar(&self.bar, self.history_rail());
    }
}
