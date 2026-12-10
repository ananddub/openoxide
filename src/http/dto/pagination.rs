use laravel::pagination::CursorPaginator;
use serde::Serialize;

#[derive(Serialize)]
pub struct ResultList<T> {
    pub results: Vec<T>,
    pub next_page_token: Option<String>,
}

impl<T> ResultList<T> {
    pub fn from_page<R: Into<T>>(page: CursorPaginator<R>) -> Self {
        let next_page_token = page.next_cursor().map(|cursor| cursor.to_string());

        Self {
            results: page.into_items().into_iter().map(Into::into).collect(),
            next_page_token,
        }
    }
}

#[laravel::query]
pub struct PageQuery {
    pub max_page_size: Option<u64>,
    pub page_token: Option<String>,
}

impl PageQuery {
    pub fn page_size(&self) -> u64 {
        page_size(self.max_page_size)
    }
}

pub fn page_size(requested: Option<u64>) -> u64 {
    requested.unwrap_or(20).clamp(1, 100)
}
