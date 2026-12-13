//! Optional AI helper. Calls an OpenAI-compatible chat completions endpoint with
//! the user's own key, so the app itself needs no backend. Nothing is sent
//! unless the assistant is enabled and the user actually asks a question.

use serde::{Deserialize, Serialize};

use crate::config::Config;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiMessage {
    pub role: String,
    pub content: String,
}

pub fn default_model(provider: &str) -> &'static str {
    match provider {
        "openai" => "gpt-4o-mini",
        "deepseek" => "deepseek-chat",
        _ => "deepseek/deepseek-chat",
    }
}

fn base_url(cfg: &Config) -> String {
    let custom = cfg.ai_base_url.trim().trim_end_matches('/');
    if !custom.is_empty() {
        return custom.to_string();
    }
    match cfg.ai_provider.as_str() {
        "openai" => "https://api.openai.com/v1".into(),
        "deepseek" => "https://api.deepseek.com/v1".into(),
        _ => "https://openrouter.ai/api/v1".into(),
    }
}

fn system_prompt(context: Option<&str>) -> String {
    let mut prompt = String::from(
        "Ты встроенный помощник приложения Zapret Nova — оболочки для обхода DPI (zapret, winws/winws2) \
на Windows. Отвечай кратко и по делу, на языке пользователя, шагами. Ты можешь объяснять диагностику, \
стратегии, QUIC/TLS-фрагментацию, работу драйвера WinDivert, Telegram-прокси и автоподбор. \
Не выдумывай несуществующие кнопки и параметры, не проси секреты и API-ключи, не предлагай скачивать \
бинарники со сторонних сайтов. Если данных не хватает — скажи, какой экран открыть. \
Важно: любые изменения обхода требуют прав администратора; советуй проверить факт загрузки YouTube-видео.\
",
    );
    if let Some(ctx) = context.map(str::trim).filter(|c| !c.is_empty()) {
        let clipped: String = ctx.chars().take(6000).collect();
        prompt.push_str("\n\nТекущее состояние приложения (JSON, без секретов):\n");
        prompt.push_str(&clipped);
    }
    prompt
}

fn friendly(status: u16, body: &str) -> String {
    let head: String = body.chars().take(240).collect();
    match status {
        400 => format!("Провайдер отклонил запрос (400). Проверьте название модели. {head}"),
        401 | 403 => "Ключ не принят провайдером. Проверьте API-ключ и доступ к выбранной модели.".into(),
        402 => "Провайдер сообщает о нулевом балансе. Пополните счёт или выберите другую модель.".into(),
        404 => format!("Модель или адрес не найдены (404). {head}"),
        429 => "Слишком много запросов к провайдеру. Подождите минуту и попробуйте снова.".into(),
        s if s >= 500 => "Провайдер временно недоступен. Попробуйте позже.".into(),
        _ => format!("Ошибка провайдера ({status}). {head}"),
    }
}

pub async fn ask(
    cfg: &Config,
    messages: Vec<AiMessage>,
    context: Option<String>,
) -> Result<String, String> {
    if !cfg.ai_enabled {
        return Err("Помощник выключен в настройках".into());
    }
    if cfg.ai_key.trim().is_empty() {
        return Err("Укажите API-ключ в настройках помощника".into());
    }
    let model = {
        let m = cfg.ai_model.trim();
        if m.is_empty() {
            default_model(&cfg.ai_provider)
        } else {
            m
        }
    };

    let mut chat: Vec<AiMessage> = Vec::new();
    chat.push(AiMessage {
        role: "system".into(),
        content: system_prompt(context.as_deref()),
    });
    for m in messages.into_iter().rev().take(16).rev() {
        let role = match m.role.as_str() {
            "assistant" => "assistant",
            _ => "user",
        };
        let content: String = m.content.chars().take(4000).collect();
        if content.trim().is_empty() {
            continue;
        }
        chat.push(AiMessage {
            role: role.into(),
            content,
        });
    }
    if chat.len() < 2 {
        return Err("Пустой запрос".into());
    }

    let body = serde_json::json!({
        "model": model,
        "messages": chat,
        "temperature": 0.3,
        "max_tokens": 900,
    });

    let client = reqwest::Client::builder()
        .user_agent("ZapretNova/0.5 (+https://github.com/IzlomVtapkah/zapret-nova)")
        .timeout(std::time::Duration::from_secs(90))
        .build()
        .map_err(|e| e.to_string())?;
    let mut req = client
        .post(format!("{}/chat/completions", base_url(cfg)))
        .bearer_auth(cfg.ai_key.trim())
        .json(&body);
    if cfg.ai_provider == "openrouter" && cfg.ai_base_url.trim().is_empty() {
        req = req
            .header("HTTP-Referer", "https://github.com/IzlomVtapkah/zapret-nova")
            .header("X-Title", "Zapret Nova");
    }

    let resp = req
        .send()
        .await
        .map_err(|e| format!("Нет связи с помощником: {e}"))?;
    let status = resp.status();
    let text = resp.text().await.map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(friendly(status.as_u16(), &text));
    }
    let value: serde_json::Value =
        serde_json::from_str(&text).map_err(|_| "Провайдер вернул неожиданный ответ".to_string())?;
    let answer = value
        .get("choices")
        .and_then(|c| c.as_array())
        .and_then(|c| c.first())
        .and_then(|c| c.get("message"))
        .and_then(|m| m.get("content"))
        .and_then(|c| c.as_str())
        .unwrap_or_default()
        .trim()
        .to_string();
    if answer.is_empty() {
        return Err("Провайдер вернул пустой ответ".into());
    }
    Ok(answer)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_and_urls() {
        let mut cfg = Config::default();
        cfg.ai_provider = "openai".into();
        assert_eq!(base_url(&cfg), "https://api.openai.com/v1");
        cfg.ai_provider = "deepseek".into();
        assert_eq!(base_url(&cfg), "https://api.deepseek.com/v1");
        cfg.ai_base_url = "http://localhost:11434/v1/".into();
        assert_eq!(base_url(&cfg), "http://localhost:11434/v1");
        assert!(!default_model("openrouter").is_empty());
    }

    #[test]
    fn system_prompt_clips_context() {
        let big = "x".repeat(9000);
        let p = system_prompt(Some(&big));
        assert!(p.len() < 9000);
    }

    #[test]
    fn errors_are_friendly() {
        assert!(friendly(401, "").contains("Ключ"));
        assert!(friendly(429, "").contains("Подождите"));
        assert!(friendly(500, "").contains("недоступен"));
    }
}
