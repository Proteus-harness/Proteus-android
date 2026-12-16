//! Local, deterministic transcript. No access to the user's real sessions.
use std::collections::VecDeque;

pub const MODELS: [&str; 3] = ["GPT-6.3 Astra", "GPT-6.2 Sol", "GPT-6 Luna"];
pub const EFFORTS: [&str; 3] = ["low", "medium", "high"];
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Choice {
    pub model: usize,
    pub effort: usize,
}
impl Default for Choice {
    fn default() -> Self {
        Self {
            model: 0,
            effort: 2,
        }
    }
}
impl Choice {
    pub fn label(self) -> String {
        format!("{} · {}", MODELS[self.model], EFFORTS[self.effort])
    }
}

pub const REPORT: &str = "Обновил мобильный клиент";
pub const TASKS: [(&str, bool); 3] = [
    ("Восстановление чата", true),
    ("Выбор папки", true),
    ("Проверка на телефоне", false),
];
pub const TABLE: [(&str, &str); 3] = [
    ("Экран", "Состояние"),
    ("Чат", "Готов"),
    ("Проекты", "Готовы"),
];
pub const CODE: &str = "proteus update --check";
pub const TOOLS: [&str; 5] = [
    "Открыть проект",
    "Найти экран чата",
    "Прочитать настройки",
    "Проверить сборку",
    "Сверить версию",
];

#[derive(Clone, Copy, PartialEq)]
pub enum Status {
    Streaming,
    Complete,
    Stopped,
}
pub struct Turn {
    pub question: String,
    pub choice: Choice,
    pub answer: String,
    pub report: bool,
    pub status: Status,
    pub stamp: &'static str,
}
impl Turn {
    fn sample(question: &str, answer: &str, stamp: &'static str) -> Self {
        Self {
            question: question.into(),
            choice: Choice::default(),
            answer: answer.into(),
            report: false,
            status: Status::Complete,
            stamp,
        }
    }
    pub fn copy_text(&self) -> String {
        let mut text = self.answer.clone();
        if self.report {
            for (name, done) in TASKS {
                text.push_str(&format!("\n[{}] {name}", if done { "x" } else { " " }));
            }
            for (name, state) in TABLE {
                text.push_str(&format!("\n{name}: {state}"));
            }
            text.push_str(&format!("\n{CODE}"));
        }
        text
    }
}

#[derive(Default)]
pub struct Session {
    pub turns: Vec<Turn>,
    pub queue: VecDeque<String>,
    // Stopping a reply must never implicitly send old drafts on the next tap.
    pub drafts: Vec<String>,
    pub choice: Choice,
    remaining: VecDeque<String>,
}
impl Session {
    pub fn example() -> Self {
        let mut report = Turn::sample("Проверь интерфейс на узком экране", REPORT, "16:24");
        report.report = true;
        Self {
            turns: vec![
                Turn::sample(
                    "Начнём с макета чата",
                    "Это локальный пример. История живёт в памяти, а ответы воспроизводятся без подключения к компьютеру.",
                    "16:18",
                ),
                Turn::sample(
                    "Как выделить текст?",
                    "Зажми слово в сообщении и проведи пальцем до конца фразы. Сверху появится кнопка копирования.",
                    "16:19",
                ),
                Turn::sample(
                    "А что с очередью?",
                    "Отправь ещё одно сообщение во время ответа. Оно дождётся своей очереди. Нажми на него, чтобы вернуть текст в пустое поле ввода.",
                    "16:21",
                ),
                Turn::sample(
                    "Где выбрать модель?",
                    "Нажми на название над полем ввода. Выбор для следующего ответа не изменит уже начатый.",
                    "16:22",
                ),
                report,
            ],
            ..Default::default()
        }
    }
    pub fn busy(&self) -> bool {
        self.turns
            .last()
            .is_some_and(|t| t.status == Status::Streaming)
    }
    pub fn submit(&mut self, text: &str) {
        if text.trim().is_empty() {
            return;
        }
        self.queue.push_back(text.trim().to_owned());
        if !self.busy() {
            self.start_next();
        }
    }
    fn start_next(&mut self) {
        let Some(question) = self.queue.pop_front() else {
            return;
        };
        let response = format!(
            "Сообщение принято локально. Для этого ответа выбраны {} и уровень {}. Это демонстрация потока текста, без запроса к модели.",
            MODELS[self.choice.model], EFFORTS[self.choice.effort]
        );
        self.remaining = response.split_inclusive(' ').map(str::to_owned).collect();
        self.turns.push(Turn {
            question,
            choice: self.choice,
            answer: String::new(),
            report: false,
            status: Status::Streaming,
            stamp: "Демо",
        });
    }
    pub fn tick(&mut self) {
        if let Some(word) = self.remaining.pop_front() {
            let turn = self.turns.last_mut().unwrap();
            turn.answer.push_str(&word);
            if self.remaining.is_empty() {
                turn.status = Status::Complete;
                self.start_next();
            }
        }
    }
    pub fn stop(&mut self) {
        if self.busy() {
            self.turns.last_mut().unwrap().status = Status::Stopped;
            self.remaining.clear();
            self.drafts.extend(self.queue.drain(..));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn changes_affect_the_next_response_only() {
        let mut s = Session::default();
        s.submit("1");
        s.submit("2");
        s.submit("3");
        s.choice.model = 1;
        while s.busy() {
            s.tick();
        }
        assert_eq!(
            s.turns
                .iter()
                .map(|t| t.question.as_str())
                .collect::<Vec<_>>(),
            ["1", "2", "3"]
        );
        assert!(s.turns[0].answer.contains(MODELS[0]));
        assert!(s.turns[1].answer.contains(MODELS[1]));
    }
    #[test]
    fn stop_does_not_dispatch_queued_text() {
        let mut s = Session::default();
        s.submit(" ");
        assert!(!s.busy());
        s.submit("first");
        s.tick();
        s.submit("next");
        s.stop();
        s.tick();
        assert!(!s.busy());
        assert_eq!(s.drafts, ["next"]);
        assert_eq!(s.turns.len(), 1);
        s.submit("unrelated");
        while s.busy() {
            s.tick();
        }
        assert_eq!(s.drafts, ["next"]);
        assert_eq!(s.turns.len(), 2);
        assert_eq!(s.turns[1].question, "unrelated");
    }
    #[test]
    fn report_copy_has_table_and_command() {
        let s = Session::example();
        let text = s.turns.last().unwrap().copy_text();
        assert!(
            text.contains(CODE) && text.contains("[ ] Проверка") && text.contains("Чат: Готов")
        );
    }
}
