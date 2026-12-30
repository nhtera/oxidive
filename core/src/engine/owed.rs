//! A task that asks for words to be written, ended with nothing written and
//! nothing on the screen that shows them: that is no end.
use super::*;

/// Whether the user asks for text to be put somewhere.
fn asks_for_text(task: &str) -> bool {
    let t = task.to_lowercase();
    let w: Vec<&str> = t.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let after = |i: usize, not: &[&str]| i == 0 || !not.contains(&w[i - 1]);
    (0..w.len()).any(|i| match w[i] {
        "type" => after(i, &["a", "the", "this", "that", "each", "which", "what", "file", "of", "any", "same", "by", "whose"]) && w.get(i + 1) != Some(&"of"),
        "write" => after(i, &["can", "to", "who", "you", "i"]) || w[i.saturating_sub(3)..i].iter().any(|b| matches!(*b, "want" | "need" | "like")),
        "add" => w[i + 1..].iter().take(3).any(|n| matches!(*n, "line" | "word" | "words" | "sentence" | "text")),
        "gõ" => true,
        "viết" => after(i, &["bài", "chữ", "người", "đã", "cái", "được"]),
        "điền" => true,
        "thêm" => w[i + 1..].iter().take(3).any(|n| matches!(*n, "dòng" | "chữ" | "câu")),
        _ => false,
    })
}

impl Run<'_> {
    /// After each action that went through: whether it may have put text
    /// somewhere.
    pub(super) fn note_written(&mut self, call: &FnCall) {
        self.wrote |= match call.name.as_str() {
            "type_text" | "set_value" | "fill_form" | "files" | "stroke" | "open_url" | "drag" | "web_fill" | "web_tool" | "clipboard" | "draw" | "menu" => true,
            "key" => call.args["combo"].as_str().is_some_and(|c| c.split(',').any(|k| {
                let k = k.trim().to_lowercase();
                k == "cmd+v" || k.chars().count() == 1
            })),
            // A sign on a key pad, a paste from a menu.
            "click" => call.args["label"].as_str().is_some_and(|l| l.trim().chars().count() == 1 || ["paste", "dán"].iter().any(|p| l.to_lowercase().starts_with(p))),
            _ => false,
        };
    }

    /// The task asks for text, and none was put anywhere.
    pub(super) fn text_owed(&self) -> bool {
        self.cfg.mode == Mode::Act && !self.wrote && asks_for_text(&self.cfg.task)
    }

    pub(super) const OWED: &'static str = "the user asks for text to be written, and nothing was typed in this task. Look at the screen and type it now. If it stands there already, call done with check_label and expect, so that it is read there. If it cannot be done, say so";

    /// The end of such a task: what the planner said, and that it is not done.
    pub(super) fn not_written(&self, said: &str) -> String {
        let no = self.tell("Tôi chưa gõ chữ nào, nên việc này chưa xong. Bạn kiểm tra giúp nhé.", "I typed nothing, so this is not done. Please check it.");
        format!("{} {no}", said.trim_end()).trim_start().to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_task_that_asks_for_text_is_known_by_its_words() {
        for t in [
            "Type hello in the note", "In the window in front, leave one empty line after the last item and then add a line that says eggs", "Please write a short reply to Ana",
            "I want you to write a poem in TextEdit", "Gõ xin chào vào ghi chú", "Viết giúp mình một câu chúc", "Điền tên Minh Anh rồi gửi", "Thêm một dòng ghi trứng",
        ] {
            assert!(asks_for_text(t), "{t}");
        }
        for t in [
            "What type of lamp is on the page?", "Change the file type to PDF", "Who can write to this folder?", "Add one more table to the seating plan.", "Set the temperature to 1040",
            "Mở bài viết mới nhất", "Đọc giúp mình bài đã viết", "Thêm nhạc nền vào video", "Open the type menu", "Find the letter I write to most",
        ] {
            assert!(!asks_for_text(t), "{t}");
        }
    }
}
