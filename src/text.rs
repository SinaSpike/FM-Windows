//! egui حروف فارسی را می‌چسباند ولی ترتیب متن ترکیبی (فارسی + انگلیسی) را رعایت نمی‌کند.
//! پس متن را به تکه‌های هم‌جهت می‌شکنیم و هر تکه را جدا به egui می‌دهیم.
use eframe::egui::{Color32, FontId, TextFormat, text::{ByteIndex, LayoutJob, LayoutSection}};
use unicode_bidi::{BidiInfo, Level};

/// تکه‌ها به ترتیبی که باید از چپ به راست روی صفحه چیده شوند.
pub fn visual_runs(s: &str) -> Vec<&str> {
    let bidi = BidiInfo::new(s, Some(Level::ltr()));
    let mut out = Vec::new();
    for paragraph in &bidi.paragraphs {
        let (_, runs) = bidi.visual_runs(paragraph, paragraph.range.clone());
        out.extend(runs.into_iter().map(|r| &s[r]));
    }
    out
}

/// فقط برای «نمایش»؛ نام واقعی فایل تغییر نمی‌کند.
pub fn job(s: &str, size: f32, color: Color32) -> LayoutJob {
    let mut job = LayoutJob::default();
    let format = TextFormat { font_id: FontId::proportional(size), color, ..Default::default() };
    for run in visual_runs(s) {
        // job.append تکه‌های هم‌قالب را یکی می‌کند، پس مستقیم اضافه می‌کنیم
        let start = job.text.len();
        job.text.push_str(run);
        job.sections.push(LayoutSection {
            leading_space: 0.0,
            wrap_indent: 0.0,
            byte_range: ByteIndex(start)..ByteIndex(job.text.len()),
            format: format.clone(),
        });
    }
    job
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn latin_is_one_run() {
        assert_eq!(visual_runs("report (2).pdf"), ["report (2).pdf"]);
    }

    #[test]
    fn extension_stays_on_the_right() {
        assert_eq!(visual_runs("گزارش.pdf"), ["گزارش", ".pdf"]);
    }
}
