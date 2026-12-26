//! A WhatsApp message as Orither keeps it: its words, what it carries (a picture, a video, a voice message, a file,
//! a sticker, a place, contacts, a poll), the message it answers, the album it belongs to, and the message itself,
//! encoded, so that Orither can give it back to fetch its file, to answer it or to react to it.

use base64::Engine;
use serde_json::{Value, json};
use whatsapp_rust::prelude::*;
use whatsapp_rust::protobuf::MessageField;

use wa::message_association::AssociationType;

pub fn b64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

pub fn unb64(text: &str) -> Option<Vec<u8>> {
    base64::engine::general_purpose::STANDARD.decode(text).ok()
}

/// The message without its wrappers, encoded, as Orither keeps it. Its secret, which a poll's votes are read with,
/// may sit on a wrapper: it is kept with the message.
pub fn raw(m: &wa::Message) -> String {
    let base = m.get_base_message();
    let secret = |m: &wa::Message| m.message_context_info.as_option().and_then(|c| c.message_secret.clone());
    match secret(m) {
        Some(kept) if secret(base).is_none() => {
            let mut whole = base.clone();
            let mut context = whole.message_context_info.take().unwrap_or_default();
            context.message_secret = Some(kept);
            whole.message_context_info = MessageField::some(context);
            b64(&whole.encode_to_vec())
        }
        _ => b64(&base.encode_to_vec()),
    }
}

/// A message Orither gave back.
pub fn unraw(text: &str) -> Option<wa::Message> {
    wa::Message::decode_from_slice(&unb64(text)?).ok()
}

fn some_b64(bytes: &Option<Vec<u8>>) -> Value {
    bytes.as_ref().filter(|b| !b.is_empty()).map_or(Value::Null, |b| Value::String(b64(b)))
}

/// A poll, by whichever of the names WhatsApp gave it over time.
pub fn poll(m: &wa::Message) -> Option<&wa::message::PollCreationMessage> {
    m.poll_creation_message
        .as_option()
        .or(m.poll_creation_message_v2.as_option())
        .or(m.poll_creation_message_v3.as_option())
        .or(m.poll_creation_message_v5.as_option())
        .or(m.poll_creation_message_v6.as_option())
}

/// The numbers on a contact card.
fn numbers(vcard: &str) -> Vec<String> {
    vcard
        .lines()
        .filter(|line| line.split([':', ';']).next().is_some_and(|name| name.rsplit('.').next().is_some_and(|n| n.eq_ignore_ascii_case("TEL"))))
        .filter_map(|line| line.rsplit_once(':'))
        .map(|(_, number)| number.trim().to_owned())
        .filter(|number| !number.is_empty())
        .collect()
}

fn card(c: &wa::message::ContactMessage) -> Value {
    json!({ "name": c.display_name, "numbers": numbers(c.vcard.as_deref().unwrap_or_default()) })
}

fn video(v: &wa::message::VideoMessage, round: bool) -> Value {
    let kind = if v.gif_playback.unwrap_or(false) { "gif" } else { "video" };
    json!({ "kind": kind, "round": round, "mime": v.mimetype, "size": v.file_length, "seconds": v.seconds, "width": v.width, "height": v.height, "thumb": some_b64(&v.jpeg_thumbnail) })
}

/// What a message carries.
fn media(m: &wa::Message) -> Option<Value> {
    if let Some(i) = m.image_message.as_option() {
        return Some(json!({ "kind": "image", "mime": i.mimetype, "size": i.file_length, "width": i.width, "height": i.height, "thumb": some_b64(&i.jpeg_thumbnail) }));
    }
    if let Some(v) = m.video_message.as_option() {
        return Some(video(v, false));
    }
    // A round video, as WhatsApp records one in a chat.
    if let Some(v) = m.ptv_message.as_option() {
        return Some(video(v, true));
    }
    if let Some(a) = m.audio_message.as_option() {
        let kind = if a.ptt.unwrap_or(false) { "voice" } else { "audio" };
        return Some(json!({ "kind": kind, "mime": a.mimetype, "size": a.file_length, "seconds": a.seconds, "waveform": some_b64(&a.waveform) }));
    }
    if let Some(d) = m.document_message.as_option() {
        let name = d.file_name.clone().or_else(|| d.title.clone()).filter(|name| !name.is_empty()).unwrap_or_else(|| "File".into());
        return Some(json!({ "kind": "document", "mime": d.mimetype, "size": d.file_length, "name": name, "pages": d.page_count, "thumb": some_b64(&d.jpeg_thumbnail) }));
    }
    if let Some(s) = m.sticker_message.as_option() {
        // An animated drawing in a format of its own (Lottie, zipped), which only WhatsApp's apps play: its still
        // picture stands for it.
        let lottie = s.is_lottie.unwrap_or(false) || s.mimetype.as_deref() == Some("application/was");
        return Some(json!({ "kind": "sticker", "mime": s.mimetype, "size": s.file_length, "width": s.width, "height": s.height, "animated": s.is_animated.unwrap_or(false), "lottie": lottie, "thumb": some_b64(&s.png_thumbnail) }));
    }
    if let Some(p) = poll(m) {
        let answers: Vec<&String> = p.options.iter().filter_map(|o| o.option_name.as_ref()).collect();
        return Some(json!({ "kind": "poll", "question": p.name, "answers": answers, "multiple": p.selectable_options_count.unwrap_or(0) != 1 }));
    }
    if let Some(l) = m.location_message.as_option() {
        return Some(json!({ "kind": "location", "lat": l.degrees_latitude, "lng": l.degrees_longitude, "name": l.name, "address": l.address, "thumb": some_b64(&l.jpeg_thumbnail) }));
    }
    if let Some(l) = m.live_location_message.as_option() {
        return Some(json!({ "kind": "location", "lat": l.degrees_latitude, "lng": l.degrees_longitude, "live": true, "thumb": some_b64(&l.jpeg_thumbnail) }));
    }
    if let Some(c) = m.contact_message.as_option() {
        return Some(json!({ "kind": "contact", "name": c.display_name, "contacts": [card(c)] }));
    }
    if let Some(c) = m.contacts_array_message.as_option() {
        return Some(json!({ "kind": "contact", "name": c.display_name, "contacts": c.contacts.iter().map(card).collect::<Vec<_>>() }));
    }
    None
}

/// The words of a business's message, whose buttons and lists only WhatsApp's apps offer.
fn business_words(m: &wa::Message) -> Option<String> {
    let said = if let Some(b) = m.buttons_message.as_option() {
        b.content_text.clone()
    } else if let Some(l) = m.list_message.as_option() {
        l.description.clone().or_else(|| l.title.clone())
    } else if let Some(i) = m.interactive_message.as_option() {
        i.body.as_option().and_then(|b| b.text.clone())
    } else if let Some(t) = m.template_message.as_option() {
        t.hydrated_template.as_option().and_then(|h| h.hydrated_content_text.clone())
    } else if let Some(r) = m.buttons_response_message.as_option() {
        match &r.response {
            Some(wa::message::buttons_response_message::Response::SelectedDisplayText(words)) => Some(words.clone()),
            _ => None,
        }
    } else if let Some(r) = m.template_button_reply_message.as_option() {
        r.selected_display_text.clone()
    } else if let Some(r) = m.list_response_message.as_option() {
        r.title.clone()
    } else if let Some(r) = m.interactive_response_message.as_option() {
        r.body.as_option().and_then(|b| b.text.clone())
    } else {
        None
    };
    said.filter(|words| !words.trim().is_empty())
}

/// The words of a message: its text, a caption, or what it says of itself.
fn words(m: &wa::Message) -> String {
    m.text_content()
        .or_else(|| m.get_caption())
        .filter(|words| !words.is_empty())
        .map(str::to_owned)
        .or_else(|| m.ptv_message.as_option().and_then(|v| v.caption.clone()))
        .or_else(|| business_words(m))
        .unwrap_or_default()
}

/// Something WhatsApp's apps show and Orither does not: what it is, to be opened on the phone.
fn elsewhere(m: &wa::Message) -> Option<&'static str> {
    Some(match m {
        m if m.group_invite_message.is_set() => "Group invitation",
        m if m.event_message.is_set() || m.event_invite_message.is_set() => "Event",
        m if m.sticker_pack_message.is_set() => "Sticker pack",
        m if m.product_message.is_set() || m.order_message.is_set() => "Product",
        m if m.send_payment_message.is_set() || m.request_payment_message.is_set() || m.payment_invite_message.is_set() => "Payment",
        m if m.call_log_messsage.is_set() || m.bcall_message.is_set() || m.scheduled_call_creation_message.is_set() => "Call",
        m if m.newsletter_admin_invite_message.is_set() || m.newsletter_follower_invite_message_v2.is_set() => "Channel invitation",
        m if m.poll_result_snapshot_message.is_set() || m.poll_result_snapshot_message_v3.is_set() => "Poll results",
        m if m.buttons_message.is_set() || m.list_message.is_set() || m.interactive_message.is_set() || m.template_message.is_set() => "Message with buttons",
        m if m.comment_message.is_set() => "Comment",
        m if m.rich_response_message.is_set() => "Reply from Meta AI",
        _ => return None,
    })
}

/// What a message is to another it hangs from.
pub enum Part {
    /// A picture or a video of an album, whose own message has this id.
    Album(String),
    /// The same picture or video as this message's, in better quality.
    Better(String),
    /// Something WhatsApp's apps fold into another message, such as the moving part of a live photo.
    Folded,
}

/// What a message hangs from, as WhatsApp marks it. The mark is on the wrapper or on the message inside it.
pub fn part(message: &wa::Message) -> Option<Part> {
    let mark = |m: &wa::Message| m.message_context_info.as_option().and_then(|c| c.message_association.as_option().cloned());
    let mark = mark(message).or_else(|| mark(message.get_base_message()))?;
    let parent = mark.parent_message_key.as_option().and_then(|k| k.id.clone()).filter(|id| !id.is_empty());
    Some(match (mark.association_type?, parent) {
        (AssociationType::MEDIA_ALBUM, Some(id)) => Part::Album(id),
        (AssociationType::HD_IMAGE_DUAL_UPLOAD | AssociationType::HD_VIDEO_DUAL_UPLOAD, Some(id)) => Part::Better(id),
        (AssociationType::UNKNOWN | AssociationType::MEDIA_ALBUM, _) => return None,
        _ => Part::Folded,
    })
}

/// What Orither keeps of a message (beside who, where and when): words, what it carries, what it answers.
pub fn describe(message: &wa::Message) -> Value {
    let m = message.get_base_message();
    let mut out = json!({ "text": words(m), "raw": raw(message), "forwarded": m.is_forwarded() });
    if m.is_view_once() || message.is_view_once() || once(m) {
        return json!({ "text": "", "elsewhere": "View once message" });
    }
    if let Some(media) = media(m) {
        out["media"] = media;
    } else if let Some(what) = elsewhere(m) {
        out["elsewhere"] = json!(what);
    }
    if let Some(Part::Album(id)) = part(message) {
        out["album"] = json!(id);
    }
    // A link's preview, as the sender's app made it: Orither asks no site itself.
    if let Some(x) = m.extended_text_message.as_option() {
        let url = x.matched_text.clone().filter(|u| u.starts_with("http"));
        let told = |text: &Option<String>| text.as_deref().is_some_and(|t| !t.trim().is_empty());
        if let Some(url) = url.filter(|_| told(&x.title) || told(&x.description)) {
            out["link"] = json!({ "url": url, "title": x.title, "description": x.description, "thumb": some_b64(&x.jpeg_thumbnail) });
        }
    }
    let Some(context) = m.context_info() else { return out };
    // It disappears so many seconds after it was sent.
    if let Some(seconds) = context.expiration.filter(|seconds| *seconds > 0) {
        out["expires"] = json!(seconds);
    }
    if !context.mentioned_jid.is_empty() {
        out["mentions"] = json!(context.mentioned_jid);
    }
    if let Some(id) = context.stanza_id.clone().filter(|i| !i.is_empty()) {
        let quoted = context.quoted_message.as_option().map(|q| q.get_base_message());
        let carried = quoted.and_then(media);
        out["quote"] = json!({
            "id": id, "from_id": context.participant, "text": quoted.map(words).unwrap_or_default(),
            "kind": carried.as_ref().map(|c| c["kind"].clone()), "thumb": carried.as_ref().map(|c| c["thumb"].clone()),
        });
    }
    out
}

/// Marked to be seen once on the picture, video or voice message itself, as some phones do beside the wrapper.
fn once(m: &wa::Message) -> bool {
    m.image_message.as_option().and_then(|x| x.view_once).unwrap_or(false)
        || m.video_message.as_option().and_then(|x| x.view_once).unwrap_or(false)
        || m.audio_message.as_option().and_then(|x| x.view_once).unwrap_or(false)
}

/// Whether a message is one to show: it has words, carries something, or is to be opened on the phone.
pub fn shown(d: &Value) -> bool {
    d["text"].as_str().is_some_and(|t| !t.is_empty()) || !d["media"].is_null() || !d["elsewhere"].is_null()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image() -> wa::Message {
        let mut i = wa::message::ImageMessage::default();
        (i.mimetype, i.width, i.height) = (Some("image/jpeg".into()), Some(1200), Some(900));
        i.jpeg_thumbnail = Some(vec![1, 2, 3]);
        let mut m = wa::Message::default();
        m.image_message = MessageField::some(i);
        m
    }

    fn wrapped(inner: wa::Message) -> MessageField<wa::message::FutureProofMessage> {
        let mut w = wa::message::FutureProofMessage::default();
        w.message = MessageField::some(inner);
        MessageField::some(w)
    }

    fn hangs(m: &mut wa::Message, how: AssociationType, parent: &str) {
        let mut key = wa::MessageKey::default();
        key.id = Some(parent.into());
        let mut mark = wa::MessageAssociation::default();
        mark.association_type = Some(how);
        mark.parent_message_key = MessageField::some(key);
        let mut context = wa::MessageContextInfo::default();
        context.message_association = MessageField::some(mark);
        m.message_context_info = MessageField::some(context);
    }

    #[test]
    fn a_picture_of_an_album_is_a_picture_of_that_album() {
        // As WhatsApp's apps send one: wrapped, with the album's message named on the wrapper.
        let mut m = wa::Message::default();
        m.associated_child_message = wrapped(image());
        hangs(&mut m, AssociationType::MEDIA_ALBUM, "ALBUM");
        let d = describe(&m);
        assert!(shown(&d));
        assert_eq!((&d["media"]["kind"], &d["media"]["width"], &d["album"]), (&json!("image"), &json!(1200), &json!("ALBUM")));
        // What is kept of it can be fetched again.
        assert!(unraw(d["raw"].as_str().unwrap()).unwrap().image_message.is_set());
        // And as older apps send one: marked, with no wrapper.
        let mut m = image();
        hangs(&mut m, AssociationType::MEDIA_ALBUM, "ALBUM");
        assert_eq!(describe(&m)["album"], "ALBUM");
        // The album's own message shows nothing by itself.
        let mut parent = wa::Message::default();
        parent.album_message = MessageField::some(wa::message::AlbumMessage::default());
        assert!(!shown(&describe(&parent)));
    }

    #[test]
    fn the_better_copy_of_a_picture_is_not_another_picture() {
        let mut m = wa::Message::default();
        m.associated_child_message = wrapped(image());
        hangs(&mut m, AssociationType::HD_IMAGE_DUAL_UPLOAD, "PLAIN");
        assert!(matches!(part(&m), Some(Part::Better(id)) if id == "PLAIN"));
        hangs(&mut m, AssociationType::MOTION_PHOTO, "PLAIN");
        assert!(matches!(part(&m), Some(Part::Folded)));
        assert!(part(&image()).is_none());
    }

    #[test]
    fn wrappers_come_off() {
        let mut disappearing = wa::Message::default();
        disappearing.ephemeral_message = wrapped(image());
        assert_eq!(describe(&disappearing)["media"]["kind"], "image");
        let mut d = wa::message::DocumentMessage::default();
        (d.file_name, d.caption) = (Some("plan.pdf".into()), Some("The plan".into()));
        let mut document = wa::Message::default();
        document.document_message = MessageField::some(d);
        let mut m = wa::Message::default();
        m.document_with_caption_message = wrapped(document);
        let d = describe(&m);
        assert_eq!((&d["media"]["name"], &d["text"]), (&json!("plan.pdf"), &json!("The plan")));
        let mut once = wa::Message::default();
        once.view_once_message_v2 = wrapped(image());
        let d = describe(&once);
        assert_eq!((&d["elsewhere"], &d["media"], &d["raw"]), (&json!("View once message"), &Value::Null, &Value::Null));
    }

    #[test]
    fn a_disappearing_message_says_when() {
        let mut context = wa::ContextInfo::default();
        context.expiration = Some(86_400);
        assert_eq!(describe(&wa::Message::text_with_context("Tea?", context))["expires"], 86_400);
        assert_eq!(describe(&wa::Message::text("Tea?"))["expires"], Value::Null);
    }

    #[test]
    fn a_polls_secret_is_kept_from_its_wrapper() {
        let mut p = wa::message::PollCreationMessage::default();
        p.name = Some("Lunch?".into());
        let mut poll = wa::Message::default();
        poll.poll_creation_message_v3 = MessageField::some(p);
        let mut m = wa::Message::default();
        m.ephemeral_message = wrapped(poll);
        let mut context = wa::MessageContextInfo::default();
        context.message_secret = Some(vec![7; 32]);
        m.message_context_info = MessageField::some(context);
        let kept = unraw(&raw(&m)).unwrap();
        assert_eq!(kept.message_context_info.as_option().unwrap().message_secret, Some(vec![7; 32]));
        assert!(super::poll(&kept).is_some());
    }

    #[test]
    fn a_contact_card_gives_its_numbers() {
        let card = "BEGIN:VCARD\nVERSION:3.0\nFN:Mary\nitem1.TEL;waid=15550003:+1 555 0003\nTEL;type=CELL:+1 555 0004\nEND:VCARD";
        assert_eq!(numbers(card), ["+1 555 0003", "+1 555 0004"]);
    }

    #[test]
    fn a_message_with_nothing_to_show_is_not_shown() {
        let mut m = wa::Message::default();
        m.sender_key_distribution_message = MessageField::some(wa::message::SenderKeyDistributionMessage::default());
        assert!(!shown(&describe(&m)));
    }
}
