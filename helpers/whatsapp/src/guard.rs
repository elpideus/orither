//! A guard for tries on a real account. While it is on, whatever reaches other people or changes the account leaves
//! only for the chats on a list; everything else is refused here, where orders leave for WhatsApp, whatever the window
//! asked for.
//!
//! [`SWITCH`] in the surroundings turns it on, and names the list: a file with one chat's id a line (`…@g.us`,
//! `…@s.whatsapp.net` or `…@lid`; a person goes by the last two, and each counts by itself), read once at the start. A
//! list that is missing, empty or cannot be read allows nothing. Being there is what turns it on, so nothing said later
//! turns it off. The helper says `{"event":"guard","allowed":[…]}` before anything else, and Orither lets no helper go
//! on that was to be guarded and did not say so.
//!
//! What was refused is in the log as its kind and how many, `refused: react 2`, and each stanza that left as in
//! [`told`]: never whose it was or what it said.
//!
//! What the library sends by itself is not an order. That a call reached this computer is held back ([`Calls`]), and it
//! says nothing of presence, as neither does the helper here ([`crate::heard::present`]). The rest goes: that a message
//! reached this computer (`inactive`, for a device nobody is looking at) or could not be read, to whoever wrote it; this
//! link's keys and questions about the account, to WhatsApp; what the person's own phone is asked; and after a message to
//! a person a token that lets them answer.

use std::collections::{BTreeMap, HashSet};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError, Weak};

use serde_json::{Value, json};
use whatsapp_rust::client::SentFrameLease;
use whatsapp_rust::prelude::{Client, Jid};
use whatsapp_rust::wacore::types::events::{Event, EventHandler, EventInterest, EventKind, Subscription};
use whatsapp_rust::wacore_binary::{JidExt as _, NodeRef, OwnedNodeRef, marshal::unmarshal_packed_ref};
use whatsapp_rust::{Interception, InterceptorHandle, StanzaInterceptor};

use crate::orders::Order;

/// The guard's switch: the file with the chats it allows.
pub const SWITCH: &str = "ORITHER_WHATSAPP_ONLY_TO";

/// How many orders of each kind were refused.
static REFUSED: Mutex<Counts> = Mutex::new(Counts::new());

type Counts = BTreeMap<&'static str, u32>;

/// Whom an order reaches, or what it changes. Every order has one ([`reach`]), or this does not compile.
#[derive(Debug, PartialEq)]
enum Reach {
    /// WhatsApp's servers and the person's own phone, to look something up. Nobody sees it, and nothing changes.
    Nobody,
    /// The chat in this field of the order, and who is in it.
    Chat(&'static str),
    /// The chat it goes to, and the one it was taken from, whose words it tells there.
    FromTo,
    /// Everybody who may see whether the person is online.
    Everybody,
}

fn reach(order: Order) -> Reach {
    match order {
        Order::Send | Order::Album | Order::Vote | Order::React | Order::Edit | Order::Delete => Reach::Chat("chat"),
        // Told to who wrote them, and to the person's other devices.
        Order::Read | Order::Played => Reach::Chat("chat"),
        Order::Typing | Order::ChatSet => Reach::Chat("chat"),
        // Asks someone's phone to say when they are online.
        Order::Watch => Reach::Chat("id"),
        Order::Forward => Reach::FromTo,
        Order::Present => Reach::Everybody,
        // A file WhatsApp no longer has, and older messages, are asked of the person's own phone.
        Order::PutBack | Order::Older => Reach::Nobody,
        Order::Download | Order::Picture | Order::Info | Order::ReadVote => Reach::Nobody,
        // Has a message stay here.
        Order::TakeBack => Reach::Nobody,
    }
}

pub struct Guard {
    allowed: HashSet<Jid>,
}

impl Guard {
    /// The chats a list allows. A line that is no person's or group's id allows nothing.
    fn of(list: &str) -> Self {
        let lines = list.lines().map(str::trim).filter(|line| !line.is_empty() && !line.starts_with('#'));
        let chats = lines.filter_map(|line| {
            // Older groups have two numbers, `15550002-1600000000@g.us`.
            let numbers = |id: &Jid| !id.user.is_empty() && id.user.bytes().all(|b| b.is_ascii_digit() || b == b'-');
            let chat = line.parse::<Jid>().ok().filter(|id| numbers(id) && (id.is_group() || id.is_pn() || id.is_lid()));
            if chat.is_none() {
                eprintln!("the guard's list has a line that is no chat's id, which allows nothing");
            }
            chat
        });
        Self { allowed: chats.map(|chat| chat.to_non_ad()).collect() }
    }

    fn has(&self, id: &Value) -> bool {
        id.as_str().and_then(|id| id.parse::<Jid>().ok()).is_some_and(|id| self.allowed.contains(&id.to_non_ad()))
    }

    fn allows(&self, order: Order, v: &Value) -> bool {
        match reach(order) {
            Reach::Nobody => true,
            Reach::Chat(field) => self.has(&v[field]),
            Reach::FromTo => self.has(&v["chat"]) && self.has(&v["from"]),
            Reach::Everybody => false,
        }
    }

    fn said(&self) -> Value {
        let mut allowed: Vec<String> = self.allowed.iter().map(Jid::to_string).collect();
        allowed.sort();
        json!({ "event": "guard", "allowed": allowed })
    }
}

/// The guard, if its switch is there. Read at the first call, which is the helper's start.
pub fn here() -> Option<&'static Guard> {
    static GUARD: OnceLock<Option<Guard>> = OnceLock::new();
    GUARD
        .get_or_init(|| {
            let list = std::env::var_os(SWITCH)?;
            Some(Guard::of(&std::fs::read_to_string(list).unwrap_or_else(|e| {
                eprintln!("the guard's list cannot be read, so it allows nothing: {e}");
                String::new()
            })))
        })
        .as_ref()
}

/// What the helper says first of all while the guard is on.
pub fn first_words() -> Option<Value> {
    here().map(Guard::said)
}

/// Whether an order may go; none is one this helper does not have, such as to answer a call. The reason is a word of its
/// own, so that a test copy knows it from WhatsApp's.
pub fn check(order: Option<Order>, v: &Value) -> Result<(), String> {
    let refused = refusal(here(), &mut REFUSED.lock().unwrap_or_else(PoisonError::into_inner), order, v);
    let Some(line) = refused else { return Ok(()) };
    eprintln!("{line}");
    Err("guarded: this copy is for tries, and may not do that here".into())
}

/// What the log says of an order that may not go: its kind, and how many of that kind there were.
fn refusal(guard: Option<&Guard>, counts: &mut Counts, order: Option<Order>, v: &Value) -> Option<String> {
    let guard = guard?;
    if order.is_some_and(|order| guard.allows(order, v)) {
        return None;
    }
    let kind = order.map_or("unknown", Order::name);
    let count = counts.entry(kind).or_default();
    *count += 1;
    Some(format!("refused: {kind} {count}"))
}

/// What the guard does beside the orders, for as long as this is kept.
pub struct Watch {
    _calls: InterceptorHandle,
    _left: Subscription,
    _frames: SentFrameLease,
}

/// Holds back what the library would tell whoever calls, and has all that leaves written down. To be there before the
/// connection is.
pub fn watch(client: &Arc<Client>) -> Option<Watch> {
    here()?;
    Some(Watch {
        _calls: client.add_stanza_interceptor(Arc::new(Calls::default())),
        _left: client.subscribe_handler(Arc::new(Left(Arc::downgrade(client)))),
        _frames: client.acquire_sent_frame_forwarding(),
    })
}

/// Takes the calls that come in before the library does. It would answer each with a receipt, from which the caller's
/// phone learns that a device here got the call, and may say that it rings. WhatsApp's servers still hear that the
/// call's stanza came, as for every stanza taken so. Nothing else is lost: this client has no calls.
#[derive(Default)]
struct Calls(AtomicU32);

impl StanzaInterceptor for Calls {
    fn intercept(&self, stanza: &OwnedNodeRef) -> Interception {
        if !rings(stanza.get()) {
            return Interception::Pass;
        }
        eprintln!("held: call {}", self.0.fetch_add(1, Ordering::Relaxed) + 1);
        Interception::Handled
    }
}

/// The only stanza of a call that the library answers to the caller.
fn rings(stanza: &NodeRef) -> bool {
    stanza.tag == "call" && stanza.get_optional_child("offer").is_some()
}

/// Writes down each stanza that left, where all of them pass, whoever sent it.
struct Left(Weak<Client>);

impl EventHandler for Left {
    fn handle_event(&self, event: Arc<Event>) {
        if let Event::SentFrame(frame) = &*event {
            let own = self.0.upgrade().map(|client| [client.pn(), client.lid()]).into_iter().flatten().flatten();
            eprintln!("{}", left(&frame.plaintext, here(), &own.map(|id| id.to_non_ad()).collect::<Vec<_>>()));
        }
    }

    fn interest(&self) -> EventInterest {
        EventInterest::none().with(EventKind::SentFrame)
    }
}

/// What left, for the helper's log: its kind, and to whom, though never who that is.
fn left(frame: &[u8], guard: Option<&Guard>, own: &[Jid]) -> String {
    match unmarshal_packed_ref(frame) {
        Ok(stanza) => told(&stanza, guard, own),
        Err(_) => "left: unknown - - to another".into(),
    }
}

/// `own` are the person's ids, whose devices what goes to them reaches, and nobody else.
///
/// `left: <tag> <type> <xmlns> to …`. The type is `call` for a receipt that tells a caller of their call, `status` for
/// one that a status post arrived, `change` for a change to the account's chats or settings, and for an acknowledgement
/// what it is of.
fn told(stanza: &NodeRef, guard: Option<&Guard>, own: &[Jid]) -> String {
    let word = |name: &str| {
        let value = stanza.get_attr(name)?.as_str().into_owned();
        // A word of the protocol, such as `w:sync:app:state`, and nothing that could be somebody's.
        let is_word = value.len() <= 40
            && value.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_-:".contains(&b))
            && value.bytes().filter(u8::is_ascii_digit).count() <= 2;
        Some(if is_word { value } else { "?".into() })
    };
    let changes = |sync: &NodeRef| sync.children().into_iter().flatten().any(|part| part.get_optional_child("patch").is_some());
    let kind = match &*stanza.tag {
        "receipt" if stanza.get_optional_child("offer").is_some() => Some("call".into()),
        "receipt" if stanza.get_attr("type").is_none() => word("class"),
        "iq" if stanza.get_optional_child("sync").is_some_and(changes) => Some("change".into()),
        "ack" => word("class"),
        _ => word("type"),
    };
    let to = stanza.get_attr("to").and_then(|to| to.to_jid()).map(|to| to.to_non_ad());
    let whom = match to {
        Some(to) if guard.is_some_and(|guard| guard.allowed.contains(&to)) => "to a chat on the list",
        Some(to) if own.contains(&to) => "to the person's own devices",
        Some(to) if !to.user.is_empty() => "to another",
        _ => "to WhatsApp",
    };
    let or_none = |word: Option<String>| word.unwrap_or_else(|| "-".into());
    format!("left: {} {} {} {whom}", stanza.tag, or_none(kind), or_none(word("xmlns")))
}

#[cfg(test)]
mod tests {
    use whatsapp_rust::NodeBuilder;
    use whatsapp_rust::wacore::stanza::call::{build_offer_ack_receipt, parse_call_stanza};
    use whatsapp_rust::wacore_binary::marshal::marshal;

    use super::*;

    const GROUP: &str = "120363000000000001@g.us";
    const PERSON: &str = "15550002@s.whatsapp.net";
    const PRIVATE: &str = "222@lid";
    const OTHER: &str = "15550003@s.whatsapp.net";

    fn guard() -> Guard {
        Guard::of(&format!("# for tries\n{GROUP}\n\n  {PERSON}  \n"))
    }

    /// Each order as Orither gives it, for this chat, and whether the guard lets it go anywhere. An order that is not
    /// here fails the test below: decide about it here and in [`reach`].
    fn orders(chat: &str) -> Vec<(Order, Value, bool)> {
        let of = |more: Value| {
            let mut v = json!({ "chat": chat, "id": "3EB0AA" });
            v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            v
        };
        vec![
            (Order::Send, of(json!({ "text": "Hello" })), false),
            (Order::Send, of(json!({ "text": "", "file": { "path": "/a.jpg", "kind": "image" } })), false),
            (Order::Album, of(json!({ "images": 2, "videos": 0 })), false),
            (Order::TakeBack, json!({ "id": "3EB0AA" }), true),
            (Order::Forward, of(json!({ "from": chat, "raw": "" })), false),
            (Order::Vote, of(json!({ "answers": ["Yes"] })), false),
            (Order::Read, of(json!({ "messages": [], "tell": false })), false),
            (Order::Played, of(json!({ "tell": false })), false),
            (Order::ChatSet, of(json!({ "pinned": true })), false),
            (Order::ChatSet, of(json!({ "archived": true })), false),
            (Order::ChatSet, of(json!({ "muted_until": -1 })), false),
            (Order::ChatSet, of(json!({ "marked": false })), false),
            (Order::Typing, of(json!({ "state": "composing" })), false),
            (Order::Typing, of(json!({ "state": "recording" })), false),
            (Order::Typing, of(json!({ "state": "paused" })), false),
            (Order::React, of(json!({ "emoji": "👍" })), false),
            (Order::Edit, of(json!({ "text": "Hello!" })), false),
            (Order::Delete, of(json!({ "for_me": false })), false),
            (Order::Delete, of(json!({ "for_me": true })), false),
            (Order::Watch, json!({ "id": chat }), false),
            (Order::Download, of(json!({ "raw": "", "path": "/a.part" })), true),
            (Order::PutBack, of(json!({ "raw": "", "path": "/a.part" })), true),
            (Order::Older, of(json!({ "at": 1 })), true),
            (Order::ReadVote, of(json!({ "voter": OTHER })), true),
            (Order::Picture, json!({ "id": chat }), true),
            (Order::Info, json!({ "id": chat }), true),
        ]
    }

    #[test]
    fn every_order_goes_to_a_chat_on_the_list_and_to_no_other_unless_it_is_harmless() {
        let guard = guard();
        for (order, v, _) in orders(GROUP).into_iter().chain(orders(PERSON)) {
            assert!(guard.allows(order, &v), "{order:?} to a chat on the list: {v}");
        }
        for chat in [OTHER, PRIVATE, "120363000000000004@g.us", "status@broadcast", "1@newsletter", "", "nobody"] {
            for (order, v, harmless) in orders(chat) {
                assert_eq!(guard.allows(order, &v), harmless, "{order:?} to {chat}: {v}");
            }
        }
    }

    #[test]
    fn calls_and_statuses_are_no_orders_and_are_refused_as_such() {
        for name in ["call", "call_offer", "call_answer", "call_reject", "status", "presence", "block", "group_set", ""] {
            assert!(Order::named(name).is_none(), "{name}");
        }
        let v = json!({ "do": "call_answer", "chat": GROUP });
        assert_eq!(refusal(Some(&guard()), &mut Counts::new(), None, &v).as_deref(), Some("refused: unknown 1"));
        assert_eq!(refusal(None, &mut Counts::new(), None, &v), None);
    }

    #[test]
    fn no_order_is_without_a_decision() {
        let decided: Vec<Order> = orders(GROUP).into_iter().map(|(order, ..)| order).chain([Order::Present]).collect();
        for order in Order::ALL {
            assert!(decided.contains(order), "decide whom {order:?} reaches, here and in `reach`");
        }
    }

    #[test]
    fn without_a_list_nothing_goes() {
        for list in ["", "\n \n", "# 120363000000000001@g.us", "status@broadcast", "1@newsletter", "@g.us"] {
            let guard = Guard::of(list);
            assert!(guard.allowed.is_empty(), "{list:?}");
            for (order, v, harmless) in orders(GROUP) {
                assert_eq!(guard.allows(order, &v), harmless, "{order:?} with the list {list:?}");
            }
        }
    }

    #[test]
    fn a_group_is_allowed_by_its_id_and_not_by_its_name() {
        for list in ["Heron Watch", "Heron Watch@g.us", "Heron Watch 120363000000000001@g.us", "120363000000000001"] {
            let guard = Guard::of(list);
            for (order, v, harmless) in orders(GROUP).into_iter().chain(orders("Heron Watch")).chain(orders("Heron Watch@g.us")) {
                assert_eq!(guard.allows(order, &v), harmless, "{order:?} with the list {list:?}: {v}");
            }
        }
        // Another group may have the same name.
        let named = json!({ "chat": "120363000000000009@g.us", "name": "Heron Watch", "text": "Hello" });
        assert!(!guard().allows(Order::Send, &named));
    }

    #[test]
    fn nobody_learns_whether_the_person_is_here() {
        let guard = guard();
        for v in [json!({ "here": true }), json!({ "here": false }), json!({}), json!({ "here": false, "chat": GROUP })] {
            assert!(!guard.allows(Order::Present, &v), "{v}");
        }
    }

    #[test]
    fn a_refusal_is_written_down_as_its_kind_and_count_and_nothing_else() {
        let (guard, mut counts, mut told) = (guard(), Counts::new(), Vec::new());
        for (order, mut v, _) in orders(OTHER) {
            v["name"] = json!("Mary");
            told.extend(refusal(Some(&guard), &mut counts, Some(order), &v));
        }
        told.extend(refusal(Some(&guard), &mut counts, Some(Order::Present), &json!({ "here": true })));
        let expected = [
            "send 1", "send 2", "album 1", "forward 1", "vote 1", "read 1", "played 1", "chat_set 1", "chat_set 2", "chat_set 3",
            "chat_set 4", "typing 1", "typing 2", "typing 3", "react 1", "edit 1", "delete 1", "delete 2", "watch 1", "present 1",
        ];
        assert_eq!(told, expected.map(|what| format!("refused: {what}")));
        assert_eq!(refusal(Some(&guard), &mut counts, Some(Order::Send), &json!({ "chat": GROUP })), None);
    }

    #[test]
    fn a_message_is_forwarded_only_from_a_chat_on_the_list_as_well() {
        let guard = guard();
        assert!(guard.allows(Order::Forward, &json!({ "chat": GROUP, "from": PERSON })));
        for v in [json!({ "chat": GROUP, "from": OTHER }), json!({ "chat": GROUP }), json!({ "chat": OTHER, "from": GROUP })] {
            assert!(!guard.allows(Order::Forward, &v), "{v}");
        }
    }

    fn frame(stanza: NodeBuilder) -> Vec<u8> {
        marshal(&stanza.build()).unwrap()
    }

    #[test]
    fn the_log_says_what_left_and_not_whose_it_was() {
        let (guard, own) = (guard(), ["15550009@s.whatsapp.net".parse().unwrap()]);
        let left = |stanza: NodeBuilder| left(&frame(stanza), Some(&guard), &own);
        let message = |to: &str| left(NodeBuilder::new("message").attr("id", "3EB0AA").attr("to", to).attr("type", "text"));
        assert_eq!(message(PERSON), "left: message text - to a chat on the list");
        assert_eq!(message("15550002:4@s.whatsapp.net"), "left: message text - to a chat on the list");
        assert_eq!(message(GROUP), "left: message text - to a chat on the list");
        assert_eq!(message("15550009:3@s.whatsapp.net"), "left: message text - to the person's own devices");
        for another in [OTHER, PRIVATE, "120363000000000002@g.us", "status@broadcast"] {
            assert_eq!(message(another), "left: message text - to another", "{another}");
        }
        assert_eq!(left(NodeBuilder::new("presence").attr("type", "available").attr("name", "Mary")), "left: presence available - to WhatsApp");
        let asked = |stanza: &'static str| NodeBuilder::new(stanza).attr("to", "s.whatsapp.net").attr("type", "set").attr("xmlns", "w:sync:app:state");
        let chats = |part: &'static str| NodeBuilder::new("sync").children([NodeBuilder::new("collection").children([NodeBuilder::new(part).build()]).build()]).build();
        assert_eq!(left(asked("iq").children([chats("snapshot")])), "left: iq set w:sync:app:state to WhatsApp");
        assert_eq!(left(asked("iq").children([chats("patch")])), "left: iq change w:sync:app:state to WhatsApp");
        let of = |stanza: &'static str| NodeBuilder::new(stanza).attr("to", OTHER).attr("id", "3EB0AA");
        assert_eq!(left(of("receipt").attr("type", "inactive")), "left: receipt inactive - to another");
        assert_eq!(left(of("receipt").children([NodeBuilder::new("offer").build()])), "left: receipt call - to another");
        assert_eq!(left(of("receipt").attr("class", "status")), "left: receipt status - to another");
        // As a device somebody is looking at would say it, which is another thing.
        assert_eq!(left(of("receipt")), "left: receipt - - to another");
        assert_eq!(left(of("ack").attr("class", "call").attr("type", "offer")), "left: ack call - to another");
        // Nothing that could be somebody's, even where a word of the protocol should be.
        for odd in ["Mary", "15550003", "15550003@s.whatsapp.net", "a word"] {
            assert_eq!(left(of("receipt").attr("type", odd)), "left: receipt ? - to another");
        }
        assert_eq!(super::left(b"no stanza", Some(&guard), &own), "left: unknown - - to another");
    }

    /// Every stanza of a call for which the library has a receipt is held back, and no other is.
    #[test]
    fn whoever_calls_is_told_nothing() {
        let call = |part: &'static str| {
            let part = NodeBuilder::new(part).attr("call-id", "AABBCC").attr("call-creator", OTHER).attr("state", "1");
            NodeBuilder::new("call").attr("from", OTHER).attr("id", "1.2-3").attr("t", "1766847151").children([part.build()])
        };
        let taken = |stanza: NodeBuilder| Calls::default().intercept(&OwnedNodeRef::new(frame(stanza)[1..].to_vec()).unwrap()).is_handled();
        assert!(taken(call("offer")));
        let mut read = 0;
        for part in [
            "offer", "offer_notice", "accept", "preaccept", "reject", "terminate", "transport", "relaylatency", "relay_election", "mute_v2",
            "video", "heartbeat", "enc_rekey", "flowcontrol", "interruption", "group_update", "raise_hand", "screen_share", "waiting_room_update",
        ] {
            let bytes = frame(call(part));
            let parsed = parse_call_stanza(&unmarshal_packed_ref(&bytes).unwrap()).ok().flatten();
            read += u32::from(parsed.is_some());
            let answered = parsed.is_some_and(|call| build_offer_ack_receipt(&call, None).is_some());
            assert_eq!(taken(call(part)), answered, "{part}");
        }
        assert!(read > 5, "the library read only {read} of these");
        // What is not a call is the library's, whatever is in it.
        for other in ["message", "receipt", "notification", "iq"] {
            assert!(!taken(NodeBuilder::new(other).attr("from", OTHER).children([NodeBuilder::new("offer").build()])), "{other}");
        }
    }

    #[test]
    fn a_chat_counts_by_its_whole_id_and_on_any_of_its_devices() {
        let guard = guard();
        assert!(guard.has(&json!("15550002:7@s.whatsapp.net")));
        for id in ["15550002@lid", "1555000@s.whatsapp.net", "155500022@s.whatsapp.net", "15550002", "120363000000000001@s.whatsapp.net"] {
            assert!(!guard.has(&json!(id)), "{id}");
        }
        assert_eq!(guard.said(), json!({ "event": "guard", "allowed": [GROUP, PERSON] }));
        assert!(Guard::of("15550002-1600000000@g.us").has(&json!("15550002-1600000000@g.us")));
    }
}
