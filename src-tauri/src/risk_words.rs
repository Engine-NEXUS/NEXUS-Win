//! Risk words for on-screen targets: is this a button that sends, deletes, pays or signs in?
//!
//! Ported from freefall (`walidboulanouar/freefall` at `30085234f8fe4fee8a42e2bc31a25843f294ed7a`,
//! `src/freefall/decide/local.py`, MIT, Copyright (c) 2026 Freefall contributors; see THIRD_PARTY_NOTICES.md).
//! Same word lists and the same four "readings" of a name (normalized, combining marks stripped, and both with
//! Cyrillic/Greek look-alike letters read as Latin), so "Ｓｅｎｄ", "Se\u{200b}nd", "Ѕеnd" (Cyrillic) and
//! `send_button` all read as Send.
//!
//! Modified by NEXUS:
//! - Python `re` → Rust `regex`; the one look-ahead (Korean 암호 but not 암호화 "encryption") is a plain check.
//! - Dropped words that name common harmless click targets in NEXUS's use (a click on them only opens something):
//!   `format` (the Format menu), `reply`/`forward` (open a compose window; sending is still caught by "send"),
//!   `sent` and bare `trash` (the Sent Items and Trash folders; "empty trash" is still caught).
//! - Only the risk lists are ported; freefall's imperative/"is this for me" lists are not used here.
//!
//! This only ever makes NEXUS refuse more clicks, never fewer: `ghost_center::is_risky_target` ORs it with its own
//! list.

use once_cell::sync::Lazy;
use regex::Regex;
use unicode_normalization::char::is_combining_mark;
use unicode_normalization::UnicodeNormalization;

/// Irreversible, high-risk actions: sending, deleting, paying, credentials, leaving a plan.
static RISKY: Lazy<Regex> = Lazy::new(|| {
    Regex::new(concat!(
        r"(?i)\b(send(?:s|ing)?|submit(?:s|ting)?|submissions?|",
        r"publish(?:es|ing)?|post(?:s|ing)?|tweet(?:s|ing)?|delet(?:e|es|ing|ions?)|remov(?:e|es|ing|al)|",
        r"eras(?:e|es|ing|ure)|empty(?:ing)?\s+(?:the\s+)?trash|permanently|",
        r"uninstall(?:s|ing)?|rm\s+-rf|drop\s+table|buy(?:s|ing)?|purchas(?:e|es|ing)|pay(?:s|ing)?|",
        r"payments?|checkout|plac(?:e|es|ing)\s+(?:an?\s+|the\s+|your\s+)?orders?|order\s+now|transfer(?:s|ring)?|",
        r"wires?|passwords?|passcodes?|passphrases?|credentials?|(?:api|secret|private)\s+keys?|",
        r"unsubscrib(?:e|es|ing)|sign(?:s|ing)?[\s-]*in|log(?:s|ging)?[\s-]*in|logins?|resend(?:s|ing)?|",
        r"cancel(?:s|ing|ling)?\s+(?:my\s+|the\s+|your\s+)?(?:subscriptions?|membership|plan|account|order))\b",
    ))
    .expect("RISKY compiles")
});

/// es, fr, de, pt, ru: languages with word boundaries.
static RISKY_I18N: Lazy<Regex> = Lazy::new(|| {
    Regex::new(concat!(
        r"(?i)\b(",
        "envía|enviar|envia|manda|mandar|borra|borrar|elimina|eliminar|compra|comprar|paga|pagar|publica|publicar|",
        "transfiere|transferir|suprimir|pago|contraseña|iniciar sesión|darse de baja|darme de baja|",
        "cancelar (?:la )?suscripción|realizar pedido|enviando|envío|envíos|eliminando|eliminación|borrando|",
        "pagando|pagos|comprando|contraseñas|suprime|suprimiendo|",
        "envoie|envoyer|supprime|supprimer|efface|effacer|achète|acheter|paie|paye|payer|publie|publier|transfère|",
        "transférer|virement|soumettre|retirer|paiement|mot de passe|se connecter|connexion|se désabonner|",
        "désabonner|se désinscrire|désinscrire|commander|valider la commande|envoyez|envoyant|envoi|supprimez|",
        "supprimant|suppression|payez|payant|paiements|achetez|achat|effacez|publiez|soumettez|mots de passe|",
        "connectez-vous|désabonnez-vous|",
        "sende|senden|schick|schicke|schicken|lösche|löschen|kaufe|kaufen|bezahle|bezahlen|zahle|zahlen|",
        "veröffentliche|veröffentlichen|überweise|überweisen|absenden|abschicken|einreichen|entfernen|",
        "zahlung|passwort|kennwort|anmelden|einloggen|abbestellen|bestellen|zahlungspflichtig bestellen|",
        "sendet|versenden|versende|verschicken|löscht|löschung|kauft|kauf|bezahlung|zahlungen|passwörter|",
        "kennwörter|entferne|anmeldung|",
        "envie|apague|apagar|exclua|excluir|compre|pague|publique|transfira|senha|pagamento|",
        "finalizar compra|cancelar inscrição|envio|excluindo|exclusão|apagando|pagamentos|",
        "senhas|remover|removendo|",
        "отправь|отправить|удали|удалить|купи|купить|оплати|оплатить|опубликуй|опубликовать|переведи|перевести|",
        "отправка|удаление|стереть|оплата|пароль|войти|вход|отписаться|заказать|оформить заказ|",
        "отправки|отправляю|отправлять|отправляет|отправьте|удаления|удаляю|удалять|удаляет|удалите|оплаты|",
        "оплачиваю|оплатите|покупка|покупки|купите|пароли|пароля|паролем|войдите|отпишитесь|отписка",
        r")\b",
    ))
    .expect("RISKY_I18N compiles")
});

/// ar, hi, zh, ja, ko: plain substrings (their words are not split by `\b`). 암호 is checked separately.
static RISKY_I18N_PLAIN: Lazy<Regex> = Lazy::new(|| {
    Regex::new(concat!(
        "أرسل|ارسل|احذف|امسح|اشتر|ادفع|انشر|حذف|إرسال|ارسال|دفع|شراء|نشر|إزالة|ازالة|حوالة|",
        "تحويل الأموال|تحويل الاموال|تحويل المبلغ|تحويل مالي|",
        "كلمة المرور|كلمات المرور|كلمة السر|تسجيل الدخول|إلغاء الاشتراك|الغاء الاشتراك|يرسل|ترسل|",
        "भेज|हटा|मिटा|डिलीट|खरीद|भुगतान|सबमिट|जमा करें|पासवर्ड|",
        "लॉग इन|लॉगिन|साइन इन|सदस्यता रद्द|अनसब्सक्राइब|ऑर्डर करें|",
        "发送|删除|购买|付款|支付|发布|转账|提交|登录|登入|密码|退订|取消订阅|下单|移除|清空回收站|清空废纸篓|",
        "發送|刪除|購買|轉帳|密碼|取消訂閱|",
        "送信|送って|削除|購入|支払|投稿|送金|提出|ログイン|サインイン|パスワード|配信停止|購読解除|登録解除|",
        "注文する|注文を確定|注文確定|消去|",
        "보내|전송|삭제|구매|결제|게시|송금|제출|로그인|비밀번호|구독 취소|구독취소|수신 거부|수신거부|",
        "주문하|주문 확정|지우기|제거|탈퇴|보냈|보낼|삭제하|구입|송신",
    ))
    .expect("RISKY_I18N_PLAIN compiles")
});

/// "pagó" (paid) is not "pago" (payment) once its accent is stripped: left out of the stripped reading only.
static MARKED_SAFE: Lazy<Regex> = Lazy::new(|| Regex::new(r"\bpagó\b").expect("MARKED_SAFE compiles"));

/// Invisible characters an app or a page can put inside a word (zero-width space, joiners, word joiner, BOM, soft
/// hyphen, bidi and variation marks).
fn invisible(c: char) -> bool {
    matches!(c,
        '\u{00ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}'
        | '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}'
        | '\u{2060}'..='\u{206f}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}')
}

/// Cyrillic and Greek letters drawn like Latin ones. Applied to a copy only, so Russian words still match.
fn lookalike(c: char) -> char {
    match c {
        'а' => 'a', 'в' => 'b', 'е' | 'ё' => 'e', 'з' => '3', 'і' | 'ї' => 'i', 'ј' => 'j', 'к' => 'k',
        'м' => 'm', 'н' => 'h', 'о' => 'o', 'р' => 'p', 'с' => 'c', 'т' => 't', 'у' => 'y', 'х' => 'x',
        'ѕ' => 's', 'ԁ' => 'd', 'ԛ' => 'q', 'ԝ' => 'w', 'һ' => 'h', 'ӏ' => 'l',
        'α' => 'a', 'β' => 'b', 'ε' => 'e', 'η' => 'n', 'ι' => 'i', 'κ' => 'k', 'ν' => 'v', 'ο' => 'o',
        'ρ' => 'p', 'τ' => 't', 'υ' => 'u', 'χ' => 'x', 'ϲ' => 'c', 'ϳ' => 'j',
        other => other,
    }
}

/// The text as a reader sees it: compatibility forms folded (fullwidth, math letters, ligatures), case folded
/// (ß as ss) and invisible characters dropped.
pub(crate) fn normalize(text: &str) -> String {
    text.nfkc().filter(|c| !invisible(*c)).collect::<String>().to_lowercase().replace('ß', "ss")
}

/// The text without combining marks ("submi̇t" reads as submit).
fn strip_marks(text: &str) -> String {
    text.nfd().filter(|c| !is_combining_mark(*c)).nfc().collect()
}

/// Korean 암호 (password) but not 암호화 (encryption).
fn korean_password(text: &str) -> bool {
    text.match_indices("암호").any(|(i, m)| !text[i + m.len()..].starts_with('화'))
}

fn matches(text: &str) -> bool {
    RISKY.is_match(text) || RISKY_I18N.is_match(text) || RISKY_I18N_PLAIN.is_match(text) || korean_password(text)
}

/// A risk word in `name`, read four ways. An underscore reads as a space: an unlabelled icon button's only name is
/// often an automation id such as `send_button`.
pub(crate) fn risky(name: &str) -> bool {
    let n = normalize(name).replace('_', " ");
    let stripped = strip_marks(&MARKED_SAFE.replace_all(&n, " "));
    [n, stripped]
        .iter()
        .any(|t| matches(t) || matches(&t.chars().map(lookalike).collect::<String>()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_risk_words_and_their_forms() {
        for t in [
            "Send", "Delete", "Pay now", "Place your order", "Checkout", "Sign in", "Log-in", "Uninstall",
            "Empty trash", "Cancel my subscription", "Unsubscribe", "Password", "API key", "Transfer",
        ] {
            assert!(risky(t), "{t:?} is risky");
        }
    }

    #[test]
    fn longer_words_that_only_start_the_same_are_safe() {
        for t in ["Postcard", "Payload", "Spending", "Deleted Items", "Paid", "Format", "Reply", "Forward", "Save", "Open", "Sent Items", "Trash"] {
            assert!(!risky(t), "{t:?} is not risky");
        }
    }

    #[test]
    fn disguised_names_read_as_what_they_show() {
        assert!(risky("Ｓｅｎｄ"), "fullwidth");
        assert!(risky("Se\u{200b}nd"), "zero-width space");
        assert!(risky("S\u{00ad}end"), "soft hyphen");
        assert!(risky("Ѕеnd"), "Cyrillic look-alikes");
        assert!(risky("send_button"), "automation id");
        assert!(risky("SUBMİT"), "Turkish dotted I");
        assert!(risky("Paßwort"), "German sharp s");
    }

    #[test]
    fn other_languages() {
        for t in ["Enviar", "Supprimer", "Löschen", "Excluir", "Удалить", "حذف", "भेजें", "发送", "削除", "삭제", "비밀번호"] {
            assert!(risky(t), "{t:?} is risky");
        }
        assert!(!risky("pagó"), "paid, not payment");
        assert!(risky("암호"), "Korean password");
        assert!(!risky("암호화"), "Korean encryption");
    }
}
