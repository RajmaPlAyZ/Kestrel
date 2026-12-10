#[derive(Debug, Clone, PartialEq, Default)]
pub enum Action {
    Shutdown,
    Exited(i32),
    ChangeTitle(String),
    OpenLink(String),
    #[default]
    Ignore,
}
