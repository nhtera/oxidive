//! What a setting reads after it was set. A slider let go beside the wanted
//! place, or a field that keeps another number, was told as set as asked: at
//! the end the panel was covered and nothing was left to compare. So the
//! number is read right after the step, on this Mac, kept with the one that
//! was wanted, and read again when its place changes.
use super::*;

/// A number as written: its value, its decimals and whether "%" follows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Num {
    v: f64,
    decimals: i32,
    percent: bool,
}

/// The numbers in a text that can be compared: no times ("0:30"), dates,
/// names with digits ("H264"), nor a mark that may stand for thousands.
pub(super) fn numbers(t: &str) -> Vec<Num> {
    let c: Vec<char> = t.replace(['−', '–'], "-").chars().collect();
    let (mut out, mut i) = (Vec::new(), 0);
    while i < c.len() {
        if !c[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        let start = i;
        while i < c.len() && (c[i].is_ascii_digit() || matches!(c[i], '.' | ',' | ':' | '/') && c.get(i + 1).is_some_and(char::is_ascii_digit)) {
            i += 1;
        }
        let word: String = c[start..i].iter().collect();
        let mark = |k: usize| c.get(k).copied().unwrap_or(' ');
        let before = if start > 0 { c[start - 1] } else { ' ' };
        if before.is_alphanumeric() || before == '_' || word.contains([':', '/']) || word.matches(['.', ',']).count() > 1 {
            continue;
        }
        let (whole, part) = word.split_once(['.', ',']).unwrap_or((&word, ""));
        if part.len() == 3 && whole != "0" || whole.len() > 7 || whole.len() > 1 && whole.starts_with('0') {
            continue;
        }
        let Ok(v) = format!("{whole}.{part}0").parse::<f64>() else { continue };
        // "10-20" is a range, "-10" a number below zero.
        let minus = before == '-' && (start < 2 || !c[start - 2].is_alphanumeric());
        let percent = mark(i) == '%' || mark(i) == ' ' && mark(i + 1) == '%';
        out.push(Num { v: if minus { -v } else { v }, decimals: part.len() as i32, percent });
    }
    out
}

/// Whether what is read is the number meant: a field may show fewer digits.
fn agrees(meant: Num, read: Num) -> bool {
    let off = (meant.v - read.v).abs();
    let last = 10f64.powi(-meant.decimals.min(read.decimals));
    let room = match meant.decimals.cmp(&read.decimals) {
        std::cmp::Ordering::Equal => 0.0,
        std::cmp::Ordering::Less => 0.5 * last,
        std::cmp::Ordering::Greater => 0.999 * last,
    };
    off <= room + 1e-9
}

/// "15 % transparent" is what a control for opacity shows as 85 %.
fn turned(text: &str) -> bool {
    let t = text.to_lowercase();
    ["transparen", "translucen", "see-through", "trong suốt", "mờ"].iter().any(|w| t.contains(w))
}

fn fits(meant: Num, read: Num, turned: bool) -> bool {
    agrees(meant, read) || turned && (meant.percent || read.percent) && agrees(Num { v: 100.0 - meant.v, ..meant }, read)
}

/// A setting with what it should be and what it last read.
#[derive(Clone, Debug)]
pub(super) struct Setting {
    pub name: String,
    pub asked: Option<String>,
    pub seen: Option<String>,
    /// Where its name and its number stand.
    name_at: [f64; 4],
    at: [f64; 4],
    /// Where it was let go for this value (0-999 across the picture), and
    /// what it read then.
    tries: Vec<(f64, f64)>,
    /// Whether its row still stands where it was read.
    here: bool,
    /// What was pressed elsewhere when the number at its place changed, and
    /// what it had read until then: a panel shows the values of the thing
    /// that is selected, so this may be another thing's.
    since: Option<(String, String)>,
}

/// A press that is meant to change values that were set.
fn sets_back(label: &str) -> bool {
    let l = format!(" {} ", label.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" "));
    ["reset", "undo", "redo", "default", "defaults", "revert", "restore", "clear", "đặt lại", "mặc định", "hoàn tác", "làm lại", "khôi phục", "xoá", "xóa"].iter().any(|w| l.contains(&format!(" {w} ")))
}

/// The parts of an answer that speak of one thing each.
fn clauses(t: &str) -> Vec<String> {
    let c: Vec<char> = t.chars().collect();
    let mut out = vec![String::new()];
    for (i, ch) in c.iter().enumerate() {
        let digit = |k: usize| c.get(k).is_some_and(char::is_ascii_digit);
        if matches!(ch, ';' | '\n' | '(' | ')') || matches!(ch, ',' | '.' | ':') && !(i > 0 && digit(i - 1) && digit(i + 1)) && *ch != ':' {
            out.push(String::new());
        } else if let Some(l) = out.last_mut() {
            l.push(*ch);
        }
    }
    out.iter().flat_map(|p| p.replace(" và ", "\n").replace(" and ", "\n").lines().map(str::to_string).collect::<Vec<_>>()).collect()
}

/// Whether a text names a setting. Two letters of a word cut off are no name.
fn names(text: &str, name: &str) -> bool {
    let name = crate::nav::fold(name);
    name.chars().filter(|c| c.is_alphabetic()).count() >= 4 && crate::nav::fold(text).contains(name.trim())
}

impl Setting {
    /// What the answer says that the last reading does not bear out. A number
    /// is this setting's when it stands with its name; one that stands with no
    /// name is, unless another setting reads just that.
    fn against(&self, summary: &str, task: &str, others: &[&Setting]) -> Option<String> {
        let turned = turned(&format!("{} {task} {summary}", self.name));
        let (mut mine, mut loose) = (Vec::new(), Vec::new());
        for c in clauses(summary) {
            let other = others.iter().any(|o| names(&c, &o.name));
            match (names(&c, &self.name), other) {
                (true, false) => mine.extend(numbers(&c)),
                (false, true) => {}
                _ => loose.extend(numbers(&c)),
            }
        }
        let named = !mine.is_empty();
        loose.retain(|n| !others.iter().any(|o| o.seen.as_deref().and_then(|s| numbers(s).first().copied()).is_some_and(|r| fits(*n, r, turned))));
        let said: Vec<Num> = mine.into_iter().chain(loose).collect();
        let asked = self.asked.as_deref().and_then(|a| numbers(a).first().copied());
        let Some(seen) = &self.seen else {
            let asked = asked.filter(|a| said.iter().any(|s| fits(*s, *a, turned)))?;
            return Some(format!("“{}”: your answer says {}, but no number could be read there", self.name, asked.v));
        };
        let read = numbers(seen).first().copied()?;
        if said.iter().any(|s| fits(*s, read, turned)) {
            return None;
        }
        let wrong = match asked {
            Some(a) if !fits(a, read, turned) => said.iter().find(|s| fits(**s, a, turned)),
            Some(_) => None,
            // Nobody said what it should be. A percentage that the request
            // names is its own when the answer or the request names it too,
            // or when nothing else was set.
            None if named || names(task, &self.name) || others.is_empty() => {
                let wanted = numbers(task);
                said.iter().find(|s| s.percent && read.percent && wanted.iter().any(|w| w.percent && fits(**s, *w, turned)))
            }
            None => None,
        }?;
        let mark = if wrong.percent { "%" } else { "" };
        Some(match &self.since {
            Some((by, was)) => format!("“{}”: your answer says {}{mark}. It read {was}, but since the press on “{by}” its place reads {seen}. A panel shows the values of the selected thing only, so that may be another thing's: select the thing you set and look which number stands there. If it is as asked, nothing is wrong: change nothing", self.name, wrong.v),
            None => format!("“{}”: your answer says {}{mark}, but it last read {seen}", self.name, wrong.v),
        })
    }
}

/// What the tries so far say about the next one.
#[derive(Debug, PartialEq)]
enum Aim {
    Unknown,
    At(f64),
    /// Side by side it reads less and more, and nothing came closer: it does
    /// not stop there. The closest it read, and where.
    Never((f64, f64)),
}

/// A knob that jumps in steps was pulled to and fro for over a minute. That
/// two tries came no closer proves nothing, though: most sliders that can be
/// set right had such a stretch. Two places side by side with the value
/// between them do.
fn next_aim(tries: &[(f64, f64)], asked: f64) -> Aim {
    let off = |t: &(f64, f64)| (t.1 - asked).abs();
    let Some(best) = tries.iter().copied().min_by(|a, b| off(a).total_cmp(&off(b))) else { return Aim::Unknown };
    let since = tries.len() - 1 - tries.iter().position(|t| off(t) <= off(&best)).unwrap_or(0);
    let span = |more: bool| {
        let x = || tries.iter().filter(move |t| if more { t.1 > asked } else { t.1 < asked }).map(|t| t.0);
        (x().fold(f64::MAX, f64::min), x().fold(f64::MIN, f64::max))
    };
    let (less, more) = (span(false), span(true));
    if less.0 > less.1 || more.0 > more.1 {
        return Aim::Unknown;
    }
    let (l, h) = if less.1 < more.0 { (less.1, more.0) } else if more.1 < less.0 { (more.1, less.0) } else { return Aim::Unknown };
    if h - l < 1.5 {
        return if since >= 2 { Aim::Never(best) } else { Aim::Unknown };
    }
    let at = |x: f64| tries.iter().rev().find(|t| t.0 == x).map_or(asked, |t| t.1);
    let part = if h - l <= 4.0 { 0.5 } else { ((asked - at(l)) / (at(h) - at(l))).clamp(0.2, 0.8) };
    Aim::At((l + (h - l) * part).round().clamp(l.floor() + 1.0, h.ceil() - 1.0))
}

type Line = ([f64; 4], String);

/// A number typed into a field that nothing has confirmed yet. Many fields
/// keep it only at Return, Tab or a click elsewhere: until then it reads
/// right while the page still holds the old number.
#[derive(Clone)]
pub(super) struct Typed {
    text: String,
    num: Num,
    /// The field with a little room for its outline.
    field: [f64; 4],
    before: vision::Frame,
}

fn middle(r: &[f64; 4]) -> f64 {
    r[1] + r[3] / 2.0
}

fn beside(a: &[f64; 4], b: &[f64; 4]) -> bool {
    a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3]
}

/// The last number of a line, as it is written there.
fn number_of(t: &str) -> Option<(Num, String)> {
    let n = numbers(t).last().copied()?;
    let at = t.rfind(|c: char| c.is_ascii_digit())?;
    let start = t[..at].rfind(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | ',' | '-' | '−' | '–'))).map_or(0, |i| i + t[i..].chars().next().map_or(1, char::len_utf8));
    let digits = &t[start..=at];
    Some((n, format!("{digits}{}", if n.percent { "%" } else { "" })))
}

/// The words that name the number: on its line, left of it, or close above.
fn name_of(lines: &[Line], (r, t): &Line) -> Option<Line> {
    let words = |t: &str| t.chars().filter(|c| c.is_alphabetic()).count() >= 2;
    let own = t.trim_end_matches(|c: char| !c.is_alphabetic());
    if words(own) && numbers(own).is_empty() {
        return Some((*r, own.trim().to_string()));
    }
    let left = lines.iter().filter(|(b, t)| b != r && words(t) && (middle(b) - middle(r)).abs() < 10.0 && b[0] < r[0]).max_by(|a, b| a.0[0].total_cmp(&b.0[0]));
    let above = || lines.iter().filter(|(b, t)| words(t) && middle(b) < middle(r) - 8.0 && middle(r) - middle(b) < 40.0 && b[0] < r[0] + r[2]).max_by(|a, b| middle(&a.0).total_cmp(&middle(&b.0)));
    left.or_else(above).cloned()
}

/// The number that belongs to a slider moved at a height, between two ends:
/// the one that changed in its row, or just above. `also_still`: a number
/// that did not change will do, when it is the only one of its row.
fn moved_number(before: &[Line], after: &[Line], y: f64, ends: (f64, f64), also_still: bool) -> Option<Line> {
    let off = |r: &[f64; 4]| (r[0] - ends.1).max(ends.0 - r[0] - r[2]).max(0.0);
    let row = |r: &[f64; 4]| (middle(r) - y).abs() <= 14.0;
    let near = |l: &&Line| number_of(&l.1).is_some() && middle(&l.0) >= y - 42.0 && middle(&l.0) <= y + 14.0;
    let was = |l: &Line| before.iter().filter(|b| beside(&b.0, &l.0)).find_map(|b| number_of(&b.1));
    let mut changed: Vec<&Line> = after.iter().filter(near).filter(|l| was(l).is_some_and(|w| number_of(&l.1).is_some_and(|n| n.0 != w.0))).collect();
    changed.sort_by(|a, b| (!row(&a.0)).cmp(&!row(&b.0)).then(off(&a.0).total_cmp(&off(&b.0))));
    if let Some(l) = changed.first() {
        return Some((*l).clone());
    }
    let still: Vec<&Line> = after.iter().filter(near).filter(|l| row(&l.0)).collect();
    match still.as_slice() {
        [l] if also_still => Some((*l).clone()),
        _ => None,
    }
}

impl Run<'_> {
    /// The lines around a place after the last step, and those of an earlier
    /// picture (`from`, else the one before the step), as far as they may be read.
    fn lines_around(&mut self, at: (f64, f64), part: [f64; 4], from: Option<Option<vision::Frame>>) -> Option<(Vec<Line>, Vec<Line>)> {
        if self.private().is_some() {
            return None;
        }
        let (w, over) = self.window_to_read(Some(at))?;
        let (l, t) = (part[0].max(w[0]), part[1].max(w[1]));
        let (r, b) = ((part[0] + part[2]).min(w[0] + w[2]), (part[1] + part[3]).min(w[1] + w[3]));
        if r - l < 8.0 || b - t < 8.0 {
            return None;
        }
        let part = [l, t, r - l, b - t];
        let free = |lines: Vec<Line>| -> Vec<Line> { lines.into_iter().filter(|(r, _)| !over.iter().any(|o| beside(o, r))).collect() };
        let before = match from.as_ref().and_then(|f| f.as_ref().or(self.last_before.as_ref())) {
            Some(f) => free(self.d.picture_lines(f, part)),
            None => Vec::new(),
        };
        let after = free(self.d.picture_lines(self.last_after.as_ref()?, part));
        Some((before, after))
    }

    /// After a step: what the setting it moved reads now, and what became of
    /// those set before.
    pub(super) fn read_back(&mut self, call: &FnCall, a: &Value, result: &mut Value, entry: &mut Value) {
        let waited = self.typed.is_some();
        self.confirmed_by(call, a, entry);
        self.rows_gone(&call.name);
        self.set_back(call, a, waited, result, entry);
        // What was read here is known, as a text read on screen is.
        for k in ["reads_now", "changed_to", "value_now"] {
            match &result[k] {
                Value::String(t) => self.read_numbers.push_str(&format!(" {t} ")),
                Value::Number(n) => self.read_numbers.push_str(&format!(" {n} ")),
                _ => {}
            }
        }
    }

    /// After a scroll or a step that brings another page, the same place is
    /// another control's; so it is where the name beside it changed.
    fn rows_gone(&mut self, tool: &str) {
        let looks = matches!(tool, "wait" | "watch_lights" | "zoom" | "read_text" | "recall" | "files" | "hover" | "screenshot" | "save_screenshot");
        let same = matches!(tool, "click" | "drag" | "mouse" | "type_text" | "key" | "set_value" | "stroke") || looks;
        for i in 0..self.settings.len() {
            if self.settings[i].here && (!same || !looks && self.changed_at(&self.settings[i].name_at.clone())) {
                self.settings[i].here = false;
            }
        }
    }

    fn set_back(&mut self, call: &FnCall, a: &Value, waited: bool, result: &mut Value, entry: &mut Value) {
        if self.game || !matches!(call.name.as_str(), "click" | "drag" | "mouse" | "type_text" | "key" | "set_value" | "scroll" | "stroke") {
            return;
        }
        let t = Instant::now();
        let wanted = a["value"].as_str().map(str::to_string).or_else(|| a["value"].as_f64().map(|v| v.to_string())).filter(|v| !numbers(v).is_empty());
        let mut read = false;
        // One found now is not looked at once more below.
        let mut fresh: Option<String> = None;
        match call.name.as_str() {
            "set_value" => {
                if let (Some(now), Some(v)) = (result["value_now"].as_str().map(str::to_string).or_else(|| result["value_now"].as_f64().map(|v| v.to_string())), &wanted) {
                    let name = a["label"].as_str().unwrap_or("").to_string();
                    self.keep(Setting { name: name.clone(), asked: Some(v.clone()), seen: Some(now), name_at: [0.0; 4], at: [0.0; 4], tries: Vec::new(), here: true, since: None });
                    fresh = Some(name);
                }
            }
            "drag" | "mouse" if a["action"].as_str() != Some("down") => {
                // The button may have moved it already as it went down.
                let mut from_picture = None;
                let (from, to) = if call.name == "drag" {
                    let p = |k: &str| Some((entry["target"][k][0].as_f64()?, entry["target"][k][1].as_f64()?));
                    (p("from"), p("to"))
                } else {
                    let to = (a["x"].as_f64().unwrap_or(500.0) / 1000.0 * self.points.0, a["y"].as_f64().unwrap_or(500.0) / 1000.0 * self.points.1);
                    let from = self.pressed_at.take().map(|(p, f)| {
                        from_picture = f;
                        p
                    });
                    (from, Some(to))
                };
                if let (Some(from), Some(to)) = (from, to)
                    && ((from.1 - to.1).abs() <= 24.0 || wanted.is_some())
                {
                    let ends = (from.0.min(to.0), from.0.max(to.0));
                    let part = [ends.0 - 340.0, from.1 - 50.0, ends.1 - ends.0 + 680.0, 72.0];
                    let (mut before, mut after) = self.lines_around(from, part, Some(from_picture)).unwrap_or_default();
                    read = true;
                    let mut found = moved_number(&before, &after, from.1, ends, wanted.is_some());
                    // Small print is missed now and then: once more with more
                    // around it, where a number is waited for.
                    if found.is_none() && wanted.is_some() {
                        let part = [part[0] - 40.0, part[1] - 40.0, part[2] + 80.0, part[3] + 80.0];
                        if let Some((_, a)) = self.lines_around(from, part, None) {
                            after = a;
                            before.clear();
                            found = moved_number(&before, &after, from.1, ends, true);
                        }
                    }
                    let x = a["to_x"].as_f64().or(a["x"].as_f64()).filter(|_| (from.1 - to.1).abs() <= 24.0);
                    fresh = self.note_reading(found, &after, wanted.clone(), a["label"].as_str().unwrap_or(""), (x, from.1), result);
                }
            }
            "mouse" => self.pressed_at = Some(((a["x"].as_f64().unwrap_or(500.0) / 1000.0 * self.points.0, a["y"].as_f64().unwrap_or(500.0) / 1000.0 * self.points.1), self.last_before.clone())),
            "type_text" => {
                let text = a["text"].as_str().unwrap_or("").trim().to_string();
                let only = text.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | ',' | '-' | '%' | ' ')) && numbers(&text).len() == 1;
                let focus = self.d.focused();
                let focused = focus.as_ref().map(|e| (e.role.clone(), [e.x, e.y, e.w, e.h]));
                let field = focus.filter(|e| crate::target::editable(e) && e.w > 0.0 && e.h > 0.0 && e.h < 60.0 && e.w < 400.0).map(|e| (e.x + e.w / 2.0, e.y + e.h / 2.0)).or(self.pointer.map(|p| (p.0 as f64, p.1 as f64)));
                if let (true, Some(at)) = (only, field) {
                    let (_, after) = self.lines_around(at, [at.0 - 340.0, at.1 - 50.0, 680.0, 72.0], None).unwrap_or_default();
                    read = true;
                    // Said only where it is another number: the field was
                    // read back already, and text that went nowhere is told.
                    let mut quiet = json!({});
                    let (here, typed) = (drawn_there(&after, at), text.clone());
                    if let Some(found) = here.clone() {
                        fresh = self.note_reading(Some(found), &after, Some(text), a["label"].as_str().unwrap_or(""), (None, at.1), &mut quiet);
                    }
                    if quiet["not_as_asked"].is_string() {
                        result["reads_now"] = quiet["reads_now"].clone();
                        result["not_as_asked"] = quiet["not_as_asked"].clone();
                    } else if let Some(now) = here
                        && !a["text"].as_str().unwrap_or("").ends_with(['\n', '\r', '\t'])
                        && self.typed_only(&typed, &now, focused)
                    {
                        result["reads_now"] = json!(format!("{} (typed, not confirmed yet)", quiet["reads_now"].as_str().unwrap_or(&typed)));
                    }
                }
            }
            _ => {}
        }
        // A number still waiting in its field is taken, or cut to what the
        // field allows, by a press elsewhere: that is its own.
        let label = a["label"].as_str().unwrap_or("").trim();
        let other = (call.name == "click" && !label.is_empty() && !waited && !sets_back(label)).then(|| label.chars().take(60).collect::<String>());
        read |= self.read_again(fresh.as_deref(), other, (call.name == "click").then(|| (a["x"].as_f64().unwrap_or(-1.0), a["y"].as_f64().unwrap_or(-1.0))), result);
        if read {
            entry["read_back_ms"] = json!(ms(t.elapsed()).round());
        }
    }

    /// Keeps a number just typed as not confirmed, unless the page shows that
    /// it took it.
    fn typed_only(&mut self, text: &str, now: &Line, focus: Option<(String, [f64; 4])>) -> bool {
        let (Some(num), Some((read, _)), Some(before)) = (numbers(text).first().copied(), number_of(&now.1), self.last_before.clone()) else { return false };
        // In a longer text Return is a line, or sends it.
        if !agrees(num, read) || focus.as_ref().is_some_and(|f| f.0 == "AXTextArea") {
            return false;
        }
        let r = focus.map(|f| f.1).filter(|f| f[2] > 0.0 && f[2] < 400.0 && f[3] > 0.0 && f[3] < 60.0 && beside(f, &now.0));
        let (r, more) = r.map_or((now.0, (90.0, 16.0)), |r| (r, (12.0, 10.0)));
        let field = [r[0] - more.0, r[1] - more.1, r[2] + 2.0 * more.0, r[3] + 2.0 * more.1];
        self.typed = Some(Typed { text: text.to_string(), num, field, before });
        if self.page_took_it() {
            self.typed = None;
        }
        self.typed.is_some()
    }

    /// Whether anything beside the field looks other than before the typing:
    /// a picture, a slider or a total that follows the number.
    fn page_took_it(&mut self) -> bool {
        let Some(t) = self.typed.clone() else { return false };
        let Some((w, mut over)) = self.window_to_read(Some((t.field[0] + t.field[2] / 2.0, middle(&t.field)))) else { return false };
        let Some(now) = &self.last_after else { return false };
        over.push(t.field);
        let (sc, cell) = (self.scale, ((8.0 * self.scale) as usize).max(1));
        let px = |v: f64| (v.max(0.0) * sc) as usize;
        let part = (px(w[0]), px(w[1]), px(w[2]), px(w[3]));
        let (cells, across) = vision::changed_cells(&t.before, now, part, cell);
        cells.iter().enumerate().filter(|(_, c)| **c).any(|(i, _)| {
            let c = [((part.0 + i % across * cell) as f64) / sc, ((part.1 + i / across * cell) as f64) / sc, cell as f64 / sc, cell as f64 / sc];
            !over.iter().any(|o| beside(o, &c))
        })
    }

    /// Return, Tab, or a step elsewhere: the field was left.
    fn confirmed_by(&mut self, call: &FnCall, a: &Value, entry: &Value) {
        let Some(t) = &self.typed else { return };
        let left = match call.name.as_str() {
            "key" => {
                let keys = a["combo"].as_str().unwrap_or("").to_lowercase();
                ["return", "enter", "tab", "esc"].iter().any(|k| keys.contains(k))
            }
            "click" | "mouse" => {
                let at = |k: &str| entry["target"][k].as_f64();
                let at = at("x").zip(at("y")).or_else(|| self.pointer.map(|p| (p.0 as f64, p.1 as f64)));
                !at.is_some_and(|(x, y)| beside(&[x, y, 1.0, 1.0], &t.field))
            }
            "scroll" | "wait" | "watch_lights" | "zoom" | "read_text" => false,
            _ => true,
        };
        if left {
            self.typed = None;
        }
    }

    /// Sends an answer back once when it calls a number set that was only
    /// typed.
    pub(super) fn not_confirmed(&mut self, summary: &str, entry: &mut Value) -> Option<String> {
        let t = self.typed.clone().filter(|_| !self.typed_told)?;
        if !numbers(summary).iter().any(|s| fits(*s, t.num, false)) || self.page_took_it() {
            return None;
        }
        self.typed_told = true;
        entry["not_confirmed"] = json!(t.text);
        Some(format!(
            "not finished yet: {} is typed, not confirmed yet. The field still waits, and nothing else on the page followed, so the old number may still count. Press tab (or return, where that sends nothing), read the field again, then call done. If the request says to leave it unconfirmed, say in your answer that it is only typed.",
            t.text
        ))
    }

    /// Keeps a setting, and gives the name it goes by: one read before at the
    /// same place keeps its name, whatever words were read beside it now.
    fn keep(&mut self, mut s: Setting) -> String {
        if let Some(o) = self.settings.iter().find(|o| o.here && o.at[2] > 0.0 && s.at[2] > 0.0 && beside(&o.at, &s.at) && o.name != s.name) {
            // Of a name and a part of it, the whole one.
            if !s.name.contains(&o.name) {
                (s.name, s.name_at) = (o.name.clone(), o.name_at);
            } else {
                let old = o.name.clone();
                self.settings.iter_mut().filter(|o| o.name == old).for_each(|o| o.name = s.name.clone());
            }
        }
        let name = s.name.clone();
        let number = |s: &Setting| s.asked.as_deref().and_then(|a| numbers(a).first().map(|n| n.v));
        if let Some(o) = self.settings.iter_mut().find(|o| o.name == s.name && number(o).is_some() && number(o) == number(&s)) {
            s.tries = std::mem::take(&mut o.tries);
        }
        self.settings.retain(|o| o.name != s.name);
        self.settings.push(s);
        if self.settings.len() > 20 {
            self.settings.remove(0);
        }
        name
    }

    /// Notes where a setting was let go and what it read there, and says
    /// where to let go next, or that it does not stop at the value.
    fn next_try(&mut self, name: &str, x: Option<f64>, read: Num, result: &mut Value) {
        let across = self.grid_scale().0;
        let Some(s) = self.settings.iter_mut().find(|s| s.name == name) else { return };
        let (Some(asked), Some(x)) = (s.asked.clone(), x) else { return };
        let Some(a) = numbers(&asked).first().copied() else { return };
        if s.tries.len() < 40 {
            s.tries.push((x, read.v));
        }
        if agrees(a, read) {
            return;
        }
        let now = s.seen.clone().unwrap_or_default();
        let mark = if read.percent { "%" } else { "" };
        match next_aim(&s.tries, a.v) {
            Aim::Unknown => {}
            Aim::At(x) => result["not_as_asked"] = json!(format!("it reads {now}, not {asked}: by the tries so far, let go at x {:.0} next (typing the number into its field is more exact, if it has one)", x / across)),
            Aim::Never((x, v)) => {
                let back = if (v - read.v).abs() > 1e-9 { format!("Let go at x {:.0} once more, where it read {v}{mark}, then stop", x / across) } else { "Leave it so".to_string() };
                result["not_as_asked"] = json!(format!("it does not stop at {asked}: let go side by side it reads less and more, never that. The closest it reached is {v}{mark}. {back}: no more tries by dragging, clicking or keys. Only a field that takes a typed number could do better. Go on with the rest of the task, and say in your answer that it cannot be set to {asked} and what it reads."));
            }
        }
    }

    /// Forgets what could not be read in the row of a height.
    fn unread_gone(&mut self, y: f64) {
        self.settings.retain(|o| o.seen.is_some() || (o.name_at[1] - y).abs() > 14.0);
    }

    fn note_reading(&mut self, found: Option<Line>, lines: &[Line], asked: Option<String>, label: &str, (x, y): (Option<f64>, f64), result: &mut Value) -> Option<String> {
        let Some(line) = found else {
            // Read in this row before: once more, close to that place.
            if let Some(i) = self.settings.iter().position(|s| s.at[2] > 0.0 && (middle(&s.at) - y).abs() <= 14.0) {
                let now = self.reading_at(&self.settings[i].clone());
                let s = &mut self.settings[i];
                if asked.is_some() && asked != s.asked {
                    s.tries.clear();
                }
                // It was moved, so what it read before says nothing now.
                (s.asked, s.seen) = (asked.clone().or(s.asked.take()), now.as_ref().map(|n| n.1.clone()));
                result["reads_now"] = json!(s.seen.as_ref().map_or("no number could be read there".into(), |n| format!("{}: {n}", s.name)));
                if let (Some(n), Some(a)) = (s.seen.as_deref().and_then(|n| numbers(n).first().copied()), asked.as_deref().and_then(|a| numbers(a).first().copied()))
                    && !agrees(a, n)
                {
                    result["not_as_asked"] = json!(other_than(s.seen.as_deref().unwrap_or(""), asked.as_deref().unwrap_or("")));
                }
                let name = s.name.clone();
                if let Some((n, _)) = now {
                    self.next_try(&name, x, n, result);
                }
                return Some(name);
            }
            let asked = asked?;
            // Nothing is made up: the number is not known.
            result["reads_now"] = json!("no number could be read there");
            let name = if label.trim().is_empty() { "the setting".to_string() } else { label.trim().to_string() };
            // One slider, whatever it was called the last time.
            self.unread_gone(y);
            self.keep(Setting { name: name.clone(), asked: Some(asked), seen: None, name_at: [0.0, y, 0.0, 0.0], at: [0.0; 4], tries: Vec::new(), here: true, since: None });
            return Some(name);
        };
        let (n, text) = number_of(&line.1)?;
        let name = name_of(lines, &line);
        result["reads_now"] = json!(match &name {
            Some((_, w)) => format!("{w}: {text}"),
            None => text.clone(),
        });
        if let Some(a) = asked.as_deref().and_then(|a| numbers(a).first().copied())
            && !agrees(a, n)
        {
            result["not_as_asked"] = json!(other_than(&text, asked.as_deref().unwrap_or("")));
        }
        let (name_at, name) = name?;
        self.unread_gone(y);
        let name = self.keep(Setting { name, asked, seen: Some(text), name_at, at: line.0, tries: Vec::new(), here: true, since: None });
        self.next_try(&name, x, n, result);
        Some(name)
    }

    /// What stands at the place of a setting now, if its name still does too.
    fn reading_at(&mut self, s: &Setting) -> Option<(Num, String)> {
        let (l, t) = (s.at[0].min(s.name_at[0]) - 12.0, s.at[1].min(s.name_at[1]) - 10.0);
        let (r, d) = ((s.at[0] + s.at[2]).max(s.name_at[0] + s.name_at[2]) + 40.0, (s.at[1] + s.at[3]).max(s.name_at[1] + s.name_at[3]) + 10.0);
        // Small print is missed now and then: once more with more around it.
        [0.0, 24.0].into_iter().find_map(|more| {
            let part = [l - 3.0 * more, t - more, r - l + 6.0 * more, d - t + 2.0 * more];
            let (_, lines) = self.lines_around((s.at[0] + s.at[2] / 2.0, middle(&s.at)), part, None)?;
            lines.iter().find(|(b, w)| beside(b, &s.name_at) && crate::nav::fold(w).contains(&crate::nav::fold(&s.name)))?;
            lines.iter().filter(|(b, _)| beside(b, &s.at)).find_map(|(_, w)| number_of(w))
        })
    }

    /// Whether the last step changed the picture at a place.
    fn changed_at(&self, r: &[f64; 4]) -> bool {
        let sc = self.scale;
        let px = (((r[0] - 6.0).max(0.0) * sc) as usize, ((r[1] - 3.0).max(0.0) * sc) as usize, ((r[2] + 12.0) * sc) as usize, ((r[3] + 6.0) * sc) as usize);
        let (Some(a), Some(b)) = (&self.last_before, &self.last_after) else { return false };
        vision::changed_cells(a, b, px, ((4.0 * sc) as usize).max(1)).0.contains(&true)
    }

    /// Reads those again whose place changed with this step, while their name
    /// still stands there: a field that takes only up to 100, a reset. What a
    /// window now covers keeps its last reading.
    fn read_again(&mut self, fresh: Option<&str>, other: Option<String>, click: Option<(f64, f64)>, result: &mut Value) -> bool {
        let mut read = false;
        for i in 0..self.settings.len() {
            let s = self.settings[i].clone();
            if s.at[2] <= 0.0 || Some(s.name.as_str()) == fresh {
                continue;
            }
            if !self.changed_at(&s.at) {
                continue;
            }
            read = true;
            let Some((n, text)) = self.reading_at(&s) else {
                // Its name was not touched, so nothing covers it: it reads
                // something else now, and what it read before is held
                // against nobody.
                if !self.changed_at(&s.name_at) {
                    (self.settings[i].seen, self.settings[i].asked) = (None, None);
                }
                continue;
            };
            let was = s.seen.as_deref().and_then(|w| numbers(w).first().copied());
            if was.is_none_or(|w| w.v != n.v) {
                // A click in its own row sets it.
                let own = click.is_some_and(|(_, y)| y >= 0.0 && (y / 1000.0 * self.points.1 - middle(&s.at)).abs() <= 14.0);
                let as_asked = |w: &str| s.asked.as_deref().and_then(|a| numbers(a).first().copied()).zip(numbers(w).first().copied()).is_some_and(|(a, w)| agrees(a, w));
                let before = s.since.as_ref().map(|(_, w)| w.clone()).or(s.seen.clone()).filter(|w| as_asked(w));
                self.settings[i].since = other.clone().filter(|_| !own && !as_asked(&text)).zip(before);
                result["changed_to"] = json!(match &self.settings[i].since {
                    Some((by, w)) => format!("the place of {} read {w} and now reads {text}. If the press on “{by}” selected another thing, that is its number, and the thing you set keeps its own", s.name),
                    None => format!("{} now reads {text}", s.name),
                });
                self.settings[i].seen = Some(text);
                // A click on its track is a try like a pull at its knob.
                if let Some((x, y)) = click
                    && x > 0.0
                    && (y / 1000.0 * self.points.1 - middle(&s.at)).abs() <= 14.0
                {
                    self.next_try(&s.name, Some(x), n, result);
                }
            }
        }
        read
    }

    /// The settings as last read, for the check before the end.
    pub(super) fn last_read(&self) -> Option<String> {
        let all: Vec<String> = self.settings.iter().map(|s| {
            let asked = s.asked.as_ref().map(|a| format!(" (wanted {a})")).unwrap_or_default();
            if let Some((by, was)) = &s.since {
                return format!("{}: {was}{asked}, but {} since the press on “{by}”, maybe of another thing", s.name, s.seen.as_deref().unwrap_or("not to be read"));
            }
            format!("{}: {}{asked}", s.name, s.seen.as_deref().unwrap_or("could not be read"))
        }).collect();
        (!all.is_empty()).then(|| all.join("; "))
    }

    /// Sends an answer back once when it names a value that the last reading
    /// contradicts, or that nothing could read.
    pub(super) fn not_as_read(&mut self, summary: &str, entry: &mut Value) -> Option<String> {
        if self.values_told {
            return None;
        }
        let task = format!("{} {}", self.cfg.task, self.ctl.partial());
        let wrong: Vec<String> = self
            .settings
            .iter()
            .enumerate()
            .filter_map(|(i, s)| s.against(summary, &task, &self.settings.iter().enumerate().filter(|(k, _)| *k != i).map(|(_, o)| o).collect::<Vec<_>>()))
            .collect();
        if wrong.is_empty() {
            return None;
        }
        self.values_told = true;
        // That look at the thing itself is the check before the end.
        self.requirements_checked |= self.settings.iter().any(|s| s.since.is_some());
        entry["not_as_read"] = json!(wrong);
        if self.settings.iter().filter(|s| wrong.iter().any(|w| w.starts_with(&format!("“{}”", s.name)))).all(|s| s.since.is_some()) {
            return Some(format!("not finished yet: {}. Then call done again. If it cannot be looked at any more, call done and say what it read when you set it.", wrong.join("; ")));
        }
        Some(format!("not finished yet: {}. All settings as last read: {}. Set right what is wrong and read it again. If it cannot be set or read, call done and say what it really reads, or that you could not check it.", wrong.join("; "), self.last_read().unwrap_or_default()))
    }
}

fn other_than(now: &str, asked: &str) -> String {
    format!("it reads {now}, not {asked}: set it again (typing the number is more exact than dragging), or say in your answer what it reads")
}

/// The number written at a field.
fn drawn_there(lines: &[Line], at: (f64, f64)) -> Option<Line> {
    let off = |r: &[f64; 4]| (r[0] - at.0).max(at.0 - r[0] - r[2]).max(0.0);
    lines.iter().filter(|(r, t)| number_of(t).is_some() && (middle(r) - at.1).abs() <= 12.0 && off(r) <= 60.0).min_by(|a, b| off(&a.0).total_cmp(&off(&b.0))).cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(t: &str) -> Vec<f64> {
        numbers(t).iter().map(|n| n.v).collect()
    }

    #[test]
    fn numbers_are_read_as_written_and_what_is_none_is_left_out() {
        assert_eq!(read("85% and −12,5 dB, x 3"), [85.0, -12.5, 3.0]);
        assert_eq!(read("10-20"), [10.0, 20.0]);
        assert!(read("0:30 16:9 27/12 H264 1.000 007").is_empty());
        assert_eq!(number_of("Opacity 84.5 %").unwrap().1, "84.5%");
        assert_eq!(number_of("Lift −5").unwrap().1, "−5");
    }

    #[test]
    fn a_press_that_sets_values_back_is_told_by_its_name() {
        assert!(["Reset", "Undo", "Đặt lại", "Reset all"].iter().all(|l| sets_back(l)));
        assert!(!["clip.mp4", "Preset", "Export", "logo.png"].iter().any(|l| sets_back(l)));
    }

    #[test]
    fn a_slider_is_given_up_only_when_the_value_lies_between_two_places_side_by_side() {
        // In steps of 8: 85 is between 849 and 850.
        assert_eq!(next_aim(&[(851.0, 88.0)], 85.0), Aim::Unknown);
        assert_eq!(next_aim(&[(851.0, 88.0), (848.0, 80.0)], 85.0), Aim::At(850.0));
        assert_eq!(next_aim(&[(851.0, 88.0), (848.0, 80.0), (850.0, 88.0)], 85.0), Aim::At(849.0));
        assert_eq!(next_aim(&[(851.0, 88.0), (848.0, 80.0), (850.0, 88.0), (849.0, 80.0)], 85.0), Aim::Never((851.0, 88.0)));
        // These came no closer twice and more, and could be set right.
        for t in [&[(815.0, 57.0), (815.0, 57.0), (826.0, 64.0), (835.0, 69.0), (815.0, 57.0)][..], &[(815.0, 57.0), (821.0, 61.0), (814.0, 57.0), (822.0, 61.0), (824.0, 63.0)], &[(815.0, 57.0), (817.0, 59.0), (821.0, 61.0), (817.0, 59.0), (824.0, 63.0), (834.0, 69.0), (815.0, 57.0), (812.0, 55.0), (822.0, 61.0)]] {
            assert!(matches!(next_aim(t, 62.0), Aim::At(x) if (821.0..=825.0).contains(&x)), "{t:?}: {:?}", next_aim(t, 62.0));
        }
        // From right to left, and tries that do not fit together.
        assert_eq!(next_aim(&[(100.0, 90.0), (200.0, 10.0)], 50.0), Aim::At(150.0));
        assert_eq!(next_aim(&[(100.0, 90.0), (200.0, 10.0), (300.0, 95.0)], 50.0), Aim::Unknown);
    }

    #[test]
    fn a_number_goes_to_the_setting_it_is_said_of() {
        let set = |name: &str, asked: Option<&str>, seen: &str| Setting { name: name.into(), asked: asked.map(str::to_string), seen: Some(seen.into()), name_at: [0.0; 4], at: [0.0; 4], tries: Vec::new(), here: true, since: None };
        let held = |all: &[Setting], answer: &str, task: &str| -> Vec<String> { all.iter().enumerate().filter_map(|(i, s)| s.against(answer, task, &all.iter().enumerate().filter(|(k, _)| *k != i).map(|(_, o)| o).collect::<Vec<_>>())).collect() };
        let all = [set("Opacity", Some("85%"), "85%"), set("Retouc", None, "17%"), set("Position", Some("400"), "400")];
        let task = "để logo ở giữa phía trên mờ 15%";
        assert!(held(&all, "Logo ở giữa phía trên, nhỏ lại. Mình hiểu \"mờ 15%\" là giảm độ đục 15%, nên độ đục là 85%.", task).is_empty());
        // In another language than the panel, and wrong.
        let all = [set("Opacity", Some("85%"), "64%"), set("Size", None, "17%")];
        assert_eq!(held(&all, "Độ đục của logo là 85%", task).len(), 1);
        // Each number with its name, the wrong one alone is held.
        let all = [set("Opacity", Some("85%"), "85%"), set("Size", Some("62%"), "57%"), set("Blur", Some("34%"), "34%")];
        let got = held(&all, "Opacity is 85%, size is 62% and blur is 34%", "opacity 85%, size 62%, blur 34%");
        assert!(got.len() == 1 && got[0].contains("Size"), "{got:?}");
    }

    #[test]
    fn the_number_that_changed_in_the_row_is_the_sliders() {
        let l = |x: f64, y: f64, t: &str| ([x, y, 40.0, 16.0], t.to_string());
        let before = [l(300.0, 100.0, "Size"), l(600.0, 100.0, "100%"), l(300.0, 130.0, "Opacity"), l(600.0, 130.0, "100%"), l(640.0, 128.0, "7")];
        let after = [l(300.0, 100.0, "Size"), l(600.0, 100.0, "100%"), l(300.0, 130.0, "Opacity"), l(600.0, 130.0, "64%"), l(640.0, 128.0, "7")];
        let got = moved_number(&before, &after, 138.0, (400.0, 500.0), true).unwrap();
        assert_eq!((got.1.as_str(), name_of(&after, &got).unwrap().1.as_str()), ("64%", "Opacity"));
        // Two that stand still: which one is not known.
        assert!(moved_number(&before, &before, 138.0, (400.0, 500.0), true).is_none());
        // Name and number on a line over the slider.
        let over = |v: &str| [l(300.0, 100.0, &format!("Blur {v}"))];
        let got = moved_number(&over("10"), &over("35"), 130.0, (300.0, 400.0), false).unwrap();
        assert_eq!(name_of(&over("35"), &got).unwrap().1, "Blur");
    }
}
