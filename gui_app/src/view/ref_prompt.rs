//! The dialogs that change tags, remotes and the branches on them.

use crate::app::{GitApp, Message};
use crate::opening::redact;
use crate::ref_admin::{counted, store_words, RefMessage, RefPrompt, REF_NAME_ID};
use crate::selection::short_hash;
use crate::theme::DesignTokens;
use iced::widget::{column, row, text, text_input};
use iced::{Alignment, Color, Element};

use super::chrome::{accent_button, command_button, field_style, tick_box, Reading};
use super::confirm::{heading, modal};

const CLEAN_UP_DOES: &str = "Packs the objects, and drops those nothing points at once they are two weeks old (git gc). \
     Undo and lost stashes go on working.";
const CLEAN_UP_COVERS: &str = "Every worktree of this repository shares these objects, so this is for all of them.";
const STALE_STAYS: &str = "Nothing changes on the server. Local branches stay, and the note afterwards says where each copy was.";
/// How many stale branches the dialog lists before it counts the rest.
const STALE_LISTED: usize = 10;

pub(super) fn ref_prompt<'a>(app: &GitApp, prompt: &'a RefPrompt, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    // These two have their own cards: more fields, and buttons of their own.
    let prompt = match prompt {
        RefPrompt::Publish(publish) => return super::publishing::publish_dialog(app, publish, tokens, reading),
        RefPrompt::Upstream(upstream) => return super::publishing::upstream_dialog(app, upstream, tokens, reading),
        RefPrompt::Flow(flow) => return super::gitflow::flow_dialog(app, flow, tokens, reading),
        RefPrompt::Lfs(lfs) => return super::lfs::lfs_dialog(app, lfs, tokens, reading),
        RefPrompt::Bisect(bisect) => return super::bisect::bisect_dialog(app, bisect, tokens, reading),
        other => other,
    };
    let remote = app.publish_box_remote();
    let fault = app.ref_prompt_fault().map(|fault| words(fault, tokens.removed, reading));
    let plain = |value: String| words(value, tokens.text_secondary, reading);
    let named = |value: &str| in_mono(value, tokens.accent_primary, reading);
    let (card, confirm) = match prompt {
        RefPrompt::NewTag { commit_id, name, message, push } => {
            let card = column![
                heading("New tag".to_string(), tokens, reading),
                words(format!("At commit {}.", short_hash(commit_id)), tokens.text_secondary, reading),
                field("Tag name", name, RefMessage::NameChanged, tokens, reading).id(REF_NAME_ID),
                field("Message (optional)", message, RefMessage::TextChanged, tokens, reading),
            ]
            .push_maybe(fault)
            .push(words(
                "With a message, the tag also records who made it and when.".to_string(),
                tokens.text_secondary,
                reading,
            ))
            .push_maybe(remote.map(|remote| tick(format!("Push to {remote}"), *push, tokens, reading)));
            (card, "Create")
        }
        RefPrompt::DeleteTag { name, everywhere } => {
            let card = column![
                heading("Delete this tag?".to_string(), tokens, reading),
                named(name),
                words("Its commit is not touched.".to_string(), tokens.text_secondary, reading),
            ]
            .push_maybe(remote.map(|remote| tick(format!("Also delete it on {remote}"), *everywhere, tokens, reading)));
            (card, "Delete")
        }
        RefPrompt::DeleteBranch { found, moved } => {
            let card = column![heading("Delete this branch?".to_string(), tokens, reading), named(&found.name)]
                .push_maybe(moved.then(|| {
                    plain("It moved while you were asked, so nothing was deleted. This is what it holds now.".to_string())
                }))
                .push_maybe(found.upstream_gone.then(|| {
                    plain("The branch it followed is gone from the remote. Often that means it was merged there.".to_string())
                }));
            let card = match found.only_here_count {
                0 => card.push(plain("Every commit on it is also on another branch or a tag.".to_string())),
                count => {
                    let title = if count == 1 {
                        "1 commit is on no other branch or tag:".to_string()
                    } else {
                        format!("{count} commits are on no other branch or tag:")
                    };
                    card.push(words(title, tokens.removed, reading)).push(commits(&found.only_here, count, tokens, reading))
                }
            };
            (card, if found.only_here_count == 0 { "Delete" } else { "Delete anyway" })
        }
        RefPrompt::DeleteRemoteBranch { found, local_too } => {
            let mut card = column![
                heading(format!("Delete this branch on {}?", found.remote), tokens, reading),
                named(&found.branch),
            ];
            card = match found.only_there_count {
                0 => card.push(plain("Every commit on it is also on another branch.".to_string())),
                count => {
                    let title = if count == 1 {
                        "1 commit is on no other branch here:".to_string()
                    } else {
                        format!("{count} commits are on no other branch here:")
                    };
                    card.push(words(title, tokens.removed, reading)).push(commits(&found.only_there, count, tokens, reading))
                }
            };
            card = if found.local_can_go {
                card.push(tick("Also delete the local branch".to_string(), *local_too, tokens, reading))
            } else {
                card.push(plain("A local branch of that name stays.".to_string()))
            };
            (card, "Delete")
        }
        RefPrompt::AddRemote { name, address } => {
            let card = column![
                heading("Add remote".to_string(), tokens, reading),
                field("Name", name, RefMessage::NameChanged, tokens, reading).id(REF_NAME_ID),
                field("Address", address, RefMessage::TextChanged, tokens, reading),
            ]
            .push_maybe(fault)
            .push(plain("Its branches are fetched straight away.".to_string()));
            (card, "Add")
        }
        RefPrompt::EditRemote { was, name, address } => {
            let push = was.push_address.as_ref();
            let card = column![
                heading(format!("Edit {}", was.name), tokens, reading),
                field("Name", name, RefMessage::NameChanged, tokens, reading).id(REF_NAME_ID),
                field("Address", address, RefMessage::TextChanged, tokens, reading),
            ]
            .push_maybe(fault)
            .push_maybe((redact(&was.address) != was.address).then(|| {
                plain("*** stands for a user name, password or token. It is kept unless you type another address.".to_string())
            }))
            .push_maybe(push.map(|push| plain(format!("Pushes go to {}, which stays as it is.", redact(push)))));
            (card, "Save")
        }
        RefPrompt::CleanUp { found, drop_stale } => {
            let card = column![
                heading("Clean up this repository".to_string(), tokens, reading),
                in_mono(&store_words(found.size), tokens.accent_primary, reading),
                plain(CLEAN_UP_DOES.to_string()),
                plain(CLEAN_UP_COVERS.to_string()),
            ];
            let card = match &found.stale {
                Ok(stale) if stale.is_empty() => card.push(plain("No remote branch here is gone from its remote.".to_string())),
                Ok(stale) => {
                    let gone = counted(stale.len() as u64, "branch that is", "branches that are");
                    let lines: Vec<String> =
                        stale.iter().take(STALE_LISTED).map(|branch| format!("{} {}", short_hash(&branch.tip), branch.name)).collect();
                    card.push(tick(format!("Also drop the local copy of {gone} gone from the remote"), *drop_stale, tokens, reading))
                        .push(commits(&lines, stale.len(), tokens, reading))
                        .push(plain(STALE_STAYS.to_string()))
                }
                Err(why) => card.push(plain(format!("Remote branches are left as they are: {why}"))),
            };
            (card, "Clean up")
        }
        RefPrompt::Publish(_) | RefPrompt::Upstream(_) | RefPrompt::Flow(_) | RefPrompt::Lfs(_) | RefPrompt::Bisect(_) => unreachable!("drawn above"),
        RefPrompt::RemoveRemote(was) => {
            let leaving = match was.branches {
                0 => "Nothing on the server changes.".to_string(),
                1 => "Its branch leaves the list. Nothing on the server changes.".to_string(),
                count => format!("Its {count} branches leave the list. Nothing on the server changes."),
            };
            let followers = (!was.followers.is_empty())
                .then(|| plain(format!("Local branches that will no longer have an upstream: {}.", was.followers.join(", "))));
            let card = column![
                heading("Remove this remote?".to_string(), tokens, reading),
                named(&was.name),
                plain(leaving),
            ]
            .push_maybe(followers);
            (card, "Remove")
        }
    };
    let buttons = row![
        accent_button(confirm, Message::Refs(RefMessage::Confirm), app.ref_prompt_ready(), tokens, reading),
        command_button("Cancel", Message::Refs(RefMessage::Cancel), true, tokens, reading),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    modal(card.push(buttons), tokens)
}

/// The first of `count` commits, a line each.
fn commits<'a>(listed: &[String], count: usize, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    let list = listed.iter().fold(column![].spacing(4), |list, line| {
        list.push(in_mono(line, tokens.text_primary, reading))
    });
    let more = count.saturating_sub(listed.len());
    list.push_maybe((more > 0).then(|| words(format!("and {more} more"), tokens.text_secondary, reading))).into()
}

fn words<'a>(value: String, ink: Color, reading: Reading) -> Element<'a, Message> {
    text(value).font(reading.font).size(reading.size).style(move |_| text::Style { color: Some(ink) }).into()
}

fn in_mono<'a>(value: &str, ink: Color, reading: Reading) -> Element<'a, Message> {
    text(value.to_string()).font(reading.mono).size(reading.mono_size).style(move |_| text::Style { color: Some(ink) }).into()
}

fn tick<'a>(label: String, on: bool, tokens: DesignTokens, reading: Reading) -> Element<'a, Message> {
    tick_box(label, on, tokens, reading).on_toggle(|on| Message::Refs(RefMessage::BoxToggled(on))).into()
}

fn field<'a>(
    hint: &str,
    value: &str,
    changed: fn(String) -> RefMessage,
    tokens: DesignTokens,
    reading: Reading,
) -> text_input::TextInput<'a, Message> {
    text_input(hint, value)
        .on_input(move |typed| Message::Refs(changed(typed)))
        .on_submit(Message::Refs(RefMessage::Confirm))
        .font(reading.font)
        .size(reading.size)
        .padding(6)
        .style(field_style(tokens))
}
