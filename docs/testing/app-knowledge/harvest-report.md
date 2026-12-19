# Harvest report (plan 251, A2)

Written by `node scripts/harvest-app-shortcuts.mjs`. Do not edit by hand.

These packs are **candidates**: NEXUS does not load them. A pack is promoted only after its chords were pressed in the real app (`promote <app> --checked "..."`).

## Sources

- `talonhub/community` at `d020b8163df6960ee6c295858f0f8f05ceb26f35` (MIT)
- `pawamoy/keycut-data` at `d5668c028d59e38a0313b8289d6718a35f180f90` (MPL-2.0)

## Candidate packs

| App | Matches | Actions | Confirm-tier |
|---|---|---|---|
| Slack (`slack`) | slack.exe, app.slack.com | 36 | 1 |
| Discord (`discord`) | discord.exe, discord.com | 23 | 4 |
| Obsidian (`obsidian`) | obsidian.exe | 4 | 0 |
| Notepad++ (`notepad_plus_plus`) | notepad++.exe | 16 | 2 |
| Thunderbird (`thunderbird`) | thunderbird.exe | 1 | 0 |
| SumatraPDF (`sumatrapdf`) | sumatrapdf.exe | 7 | 0 |
| Adobe Acrobat Reader (`acrobat_reader`) | acrobat.exe, acrord32.exe | 10 | 0 |
| Visual Studio (`visual_studio`) | devenv.exe | 19 | 3 |
| Kindle (`kindle`) | kindle.exe | 2 | 0 |
| Eclipse (`eclipse`) | eclipse.exe | 19 | 5 |
| Gmail (`gmail`) | mail.google.com | 53 | 8 |
| GitHub (`github`) | github.com | 18 | 3 |

Total: 12 packs, 208 actions.

## Dropped

| App | Action | Key | Why |
|---|---|---|---|
| slack | line_insert_down | `-` | does more than one key press |
| slack | slack_open_workspace | `-` | does more than one key press |
| slack | toggle_full_screen | `ctrl-ctrl-f` | duplicate modifier |
| discord | discord_quick_switcher | `-` | does more than one key press |
| discord | mark_channel_read | `Esc` | Esc is also bound to decline_call |
| discord | decline_call | `Esc` | Esc is also bound to mark_channel_read |
| obsidian | find_next | `-` | does more than one key press |
| obsidian | find_previous | `-` | does more than one key press |
| notepad_plus_plus | jump_line | `-` | does more than one key press |
| notepad_plus_plus | select_next_occurrence | `-` | does more than one key press |
| notepad_plus_plus | select_previous_occurrence | `-` | does more than one key press |
| notepad_plus_plus | tab_jump | `-` | does more than one key press |
| notepad_plus_plus | find_everywhere | `-` | does more than one key press |
| notepad_plus_plus | replace | `-` | does more than one key press |
| notepad_plus_plus | replace_everywhere | `-` | does more than one key press |
| thunderbird | tab_reopen | `-` | does more than one key press |
| thunderbird | tab_jump | `-` | does more than one key press |
| thunderbird | thunderbird_mod | `-` | does more than one key press |
| thunderbird | thunderbird_calendar_view | `-` | does more than one key press |
| sumatrapdf | page_current | `-` | does more than one key press |
| sumatrapdf | page_jump | `-` | does more than one key press |
| sumatrapdf | tab_jump | `-` | does more than one key press |
| sumatrapdf | page_rotate_right | `shift-ctrl-keypad_plus` | key 'keypad_plus' cannot be sent as one key |
| sumatrapdf | page_rotate_left | `shift-ctrl-keypad_minus` | key 'keypad_minus' cannot be sent as one key |
| acrobat_reader | page_current | `-` | does more than one key press |
| acrobat_reader | page_jump | `-` | does more than one key press |
| visual_studio | jump_line | `-` | does more than one key press |
| visual_studio | find_everywhere | `-` | does more than one key press |
| visual_studio | replace | `-` | does more than one key press |
| visual_studio | replace_everywhere | `-` | does more than one key press |
| visual_studio | select_previous_occurrence | `-` | does more than one key press |
| visual_studio | select_next_occurrence | `-` | does more than one key press |
| visual_studio | tab_reopen | `ctrl-1 ctrl-r enter` | key sequence (several presses) |
| visual_studio | toggle_comment | `ctrl-k ctrl-/` | key sequence (several presses) |
| visual_studio | multi_cursor_select_more_occurrences | `shift-alt->` | key '>' cannot be sent as one key |
| visual_studio | find_toggle_match_by_regex | `Alt+R` | Alt+R is also bound to replace_confirm |
| visual_studio | replace_confirm | `Alt+R` | Alt+R is also bound to find_toggle_match_by_regex |
| kindle | page_jump | `-` | does more than one key press |
| eclipse | jump_line | `-` | does more than one key press |
| eclipse | command_search | `-` | does more than one key press |
| eclipse | find_everywhere | `-` | does more than one key press |
| eclipse | replace | `-` | does more than one key press |
| eclipse | replace_everywhere | `-` | does more than one key press |
| eclipse | select_previous_occurrence | `-` | does more than one key press |
| eclipse | select_next_occurrence | `-` | does more than one key press |
| eclipse | window_open | `alt-w n` | key sequence (several presses) |
| eclipse | split_clear_all | `alt-shift-s f` | key sequence (several presses) |
| eclipse | split_clear | `alt-shift-s f` | key sequence (several presses) |
| eclipse | split_last | `alt-shift-s t` | key sequence (several presses) |
| eclipse | split_next | `alt-shift-s t` | key sequence (several presses) |
| eclipse | split_window_down | `alt-shift-s m` | key sequence (several presses) |
| eclipse | split_window_horizontally | `alt-ctrl-s s` | key sequence (several presses) |
| eclipse | split_window_right | `alt-shift-s m` | key sequence (several presses) |
| eclipse | split_window_up | `alt-shift-s m` | key sequence (several presses) |
| eclipse | split_window_vertically | `alt-shift-s s` | key sequence (several presses) |
| eclipse | split_window | `alt-ctrl-s s` | key sequence (several presses) |
| teams | - | `-` | Talon names no Windows exe or web host for this app |
| gmail | go_to_previous_inbox_section | `~` | key '~' cannot be sent as one key |
| gmail | report_spam | `!` | key '!' cannot be sent as one key |
| gmail | delete | `#` | key '#' cannot be sent as one key |
| gmail | archive_and_previous | `{` | key '{' cannot be sent as one key |
| gmail | archive_and_next | `}` | key '}' cannot be sent as one key |
| gmail | delete | `#` | key '#' cannot be sent as one key |
| gmail | send_message | `Tab Enter` | key 'Tab Enter' cannot be sent as one key |
| gmail | archive_and_next | `yo` | key sequence (several presses) |
| gmail | go_to_all_mail | `ga` | key sequence (several presses) |
| gmail | go_to_starred | `gs` | key sequence (several presses) |
| gmail | go_to_contacts | `gc` | key sequence (several presses) |
| gmail | go_to_drafts | `gd` | key sequence (several presses) |
| gmail | go_to_label | `gl` | key sequence (several presses) |
| gmail | go_to_inbox | `gi` | key sequence (several presses) |
| gmail | go_to_sent_mail | `gt` | key sequence (several presses) |
| gmail | select_all | `*a` | key '*a' cannot be sent as one key |
| gmail | select_none | `*n` | key '*n' cannot be sent as one key |
| gmail | select_read | `*r` | key '*r' cannot be sent as one key |
| gmail | select_unread | `*u` | key '*u' cannot be sent as one key |
| gmail | select_starred | `*s` | key '*s' cannot be sent as one key |
| gmail | select_unstarred | `*t` | key '*t' cannot be sent as one key |
| gmail | changes_the_directionality_of_text_composing | `Ctrl+Shift+,` | id changes_the_directionality_of_text_composing already used for Ctrl+Shift+. |
| gmail | move_to_newer_conversation | `K` | K is also bound to move_up_a_contact |
| gmail | move_up_a_contact | `K` | K is also bound to move_to_newer_conversation |
| gmail | move_to_older_conversation | `J` | J is also bound to move_down_a_contact |
| gmail | move_down_a_contact | `J` | J is also bound to move_to_older_conversation |
| gmail | return_to_conversation_list | `U` | U is also bound to return_to_contact_list_view |
| gmail | return_to_contact_list_view | `U` | U is also bound to return_to_conversation_list |
| gmail | archive | `E` | E is also bound to remove_from_current_group |
| gmail | remove_from_current_group | `E` | E is also bound to archive |
| gmail | select_conversation | `X` | X is also bound to select_contact |
| gmail | select_contact | `X` | X is also bound to select_conversation |
| gmail | label | `L` | L is also bound to group_membership |
| gmail | group_membership | `L` | L is also bound to label |
| github | go_to_notifications | `gn` | key sequence (several presses) |
| github | go_to_dashboard | `gd` | key sequence (several presses) |
| github | bring_up_this_help_dialog | `?` | key '?' cannot be sent as one key |
| github | go_to_code | `gc` | key sequence (several presses) |
| github | go_to_issues | `gi` | key sequence (several presses) |
| github | go_to_pull_requests | `gp` | key sequence (several presses) |
| github | go_to_wiki | `gw` | key sequence (several presses) |
| github | go_to_your_issues | `gi` | key sequence (several presses) |
| github | go_to_your_pull_requests | `gp` | key sequence (several presses) |
| github | scroll_left | `←` | key '←' cannot be sent as one key |
| github | scroll_right | `→` | key '→' cannot be sent as one key |
| github | scroll_up | `↑` | key '↑' cannot be sent as one key |
| github | scroll_down | `↓` | key '↓' cannot be sent as one key |
| github | scroll_all_the_way_left | `Shift-←` | key '←' cannot be sent as one key |
| github | scroll_all_the_way_right | `Shift-→` | key '→' cannot be sent as one key |
| github | scroll_all_the_way_up | `Shift-↑` | key '↑' cannot be sent as one key |
| github | scroll_all_the_way_down | `Shift-↓` | key '↓' cannot be sent as one key |
| github | open_selection | `O` | O is also bound to other_parent_commit, open_issue |
| github | other_parent_commit | `O` | O is also bound to open_selection, open_issue |
| github | open_issue | `O` | O is also bound to open_selection, other_parent_commit |
| github | activates_the_file_finder | `T` | T is also bound to toggle_visibility_of_head_labels |
| github | toggle_visibility_of_head_labels | `T` | T is also bound to activates_the_file_finder |
| github | jump_to_line | `L` | L is also bound to filter_by_or_edit_labels |
| github | filter_by_or_edit_labels | `L` | L is also bound to jump_to_line |
