# Phone notifications, SMS threads, and incoming calls (1.0.2.1)

Static notes for the transient phone engine in `core/src/phone_comms.cpp`. The
game executable was not on this machine (`game_scarlett_master.exe` was not
under `D:\Games`, `F:\Games`, `C:\Users\GHOST\AppData\Local\VIctoryBogdy`,
`F:\temp\gta6_re`, `D:\Temp`, or `F:\temp`). Nothing below is a new disassembly.
Addresses are the ones already recorded in the committed native map and in
[phone-contacts](phone-contacts-1.0.2.1.md) and
[phone-3d-apps](phone-3d-apps-1.0.2.1.md).

## Save slots stay out of this path

`VISE::_ADD_TEXT_MESSAGE` (`0x5649534554584D31`, "VISETXM1") writes a message
into the script-heap conversation list and into the saved slot run
(`text_message_shown_state = 0x00102010`). The phone reads those two tables in
lockstep. A list longer than its saved slots crashes the phone. The slot is
what the next save persists, and no native removes a delivered message. The
live host therefore does not call that writer.

`phone_comms` records a stock hash only in memory. It publishes the words
through `VISE::_SET_TEXT_LABEL` when the host bound that hook, and it calls a
save writer only when the host installed both `add_stock_message` and
`undo_stock_message`. Thread clear and shutdown run the undo before dropping
the in-memory copy. A missing undo leaves the thread in place so the caller
can retry. Production `vise_core.dll` leaves both pointers null.

The four catalog getters are named reads. Their bodies were not re-opened
here:

| Native | Hash | RVA |
| --- | --- | --- |
| `MISC::_GET_TEXT_MESSAGE_DATA` | `0x85CF5CC01E0013D5` | `0x03CD34F0` |
| `MISC::_GET_TEXT_MESSAGE_DATA_VERSION` | `0x6E4F3215992D8BC6` | `0x03CD34A0` |
| `MISC::_GET_TEXT_MESSAGE_SLOT_COUNT` | `0x1E39988B8EE0911D` | `0x03CD3550` |
| `MISC::_GET_TEXT_MESSAGE_THREAD_PARTICIPANTS` | `0xE6730FDAA0BDEE03` | `0x03CD35A0` |

## Surfaces that are safe to touch

HUD hint message type 7 (`VISE::_SHOW_HINT`, `0x56495345484E5431`) posts a box
and does not write the phone's saved message tables. Title may be empty. Body
is required. Seconds stay in 0..60. The phone notify hook asks for 6 seconds
and puts the style flags in the message field at `+0x34`.

Text labels (`VISE::_SET_TEXT_LABEL` / `VISE::_CLEAR_TEXT_LABEL`) swap a
pointer on a loaded label and put the old pointer back on clear. A missing
label returns success with a zero result, which this engine treats as "not
published". A clear that returns false, or a null clear hook, still lets the
in-memory thread go: a dead hook must not pin the thread.

`UiCallScreen` (name `0xDD4396C6`, class `0x15D17818`) is the call screen.
Bindings already verified in the contacts note:

| Field | Hash | VM offset |
| --- | --- | --- |
| `_callerNameLabel` | `0xB2A51B8C` | `+0x30` |
| `_callStatusLabel` | `0x0D958DF4` | `+0x38` |
| `_callIconTiledTextureId` | `0x0874F7D3` | `+0x40` |
| `_backgroundTiledTextureId` | `0x6BDC8A65` | `+0x48` |
| `_isOnCall` | `0x9225F6BC` | `+0x50` |

Registration is `_REGISTER_OBJECT` at `0x044CCEE0` (`0xA6F162820AC173A1`).
Field notify is `0x044CC9A0` (`0x635B9DBEC306DF1D`). `CALL` is `0x6273D2ED`.
`CELLPHONE` is `0xC44A10D7`. `phone_call_show` / `phone_call_update` /
`phone_call_end` save and restore the script's own fields. On 1.0.2.1
`can_launch` is 0: with no live screen, show still assigns an id and returns
unavailable, and the state machine still moves to ringing. `MOBILE` phone
natives change the ped phone task (`+0x70` / `+0x90`), not this screen stack.

`phone_feed_post`, `phone_message_send`, and `phone_reminder_add` validate
UTF-8 and return not-supported. The feed hook is bound so a later
implementation is used. Not-supported is a miss, not a failed notify. The
home-tile byte `_notificationVisible` (`0xF43EB017`, VM `+0x10`) and the
notification-count labels `0xA7853678` / `0xB779D600` / `0xCC808DDD` are
script-owned. This engine does not write them.

Image used by the contacts note: SHA-256
`e95020b2fa4a721db3df59fdecf75621730ac559d8835252f6c3b658d5a08993`, base
`0x140000000`.

## Built-in natives

All eight register even when no hook is bound. A missing hook, a fault, or a
game that turns the surface down leaves the in-memory record and does not
touch save tables. Every live pointer runs inside `invoke_guarded`. A fault
drops that hook until the host binds it again. There is no `VirtualQuery` on
these paths.

Lua calls go through `vise.native.call`. Contact hash 0 plus a sender or
caller string uses that string's JOAAT. Text is strict printable UTF-8: no
C0 controls, no DEL, no overlongs, no surrogates. Bodies and titles are at
most 255 bytes. Sender, caller, status, and each reply line are at most 63.
Caps: 32 notices, 32 threads, 64 messages per thread, 8 replies.

| Native | Hash | Signature |
| --- | --- | --- |
| `VISE::_PHONE_NOTIFY` | `0x5649534550484E31` | `u32,buf,buf,buf,u32->u32` |
| `VISE::_SMS_SEND` | `0x56495345534D5331` | `u32,buf,i32,u32->u32` |
| `VISE::_SMS_SET_REPLIES` | `0x56495345534D5332` | `u32,buf->i32` |
| `VISE::_SMS_POLL_REPLY` | `0x56495345534D5333` | `u32,i32->i32,u32` |
| `VISE::_SMS_CLEAR_THREAD` | `0x56495345534D5330` | `u32->b` |
| `VISE::_PHONE_INCOMING_CALL` | `0x5649534550484331` | `u32,buf,buf,u32->u32` |
| `VISE::_PHONE_CALL_STATE` | `0x5649534550484332` | `i32->u32,u32,u32` |
| `VISE::_PHONE_END_CALL` | `0x5649534550484330` | `u32->b` |

`VISE::_PHONE_NOTIFY` takes contact, sender, title, body, flags. Flags are
SMS `0x1`, call `0x2`, silent `0x4` (skip hint and feed), label `0x8`
(publish the body on the contact hash). Any other bit is refused. Silent
still stores the notice. Success is a nonzero id. The 33rd notice is
out-of-memory and the earlier ones stay.

`VISE::_SMS_SEND` takes contact, body, direction (`0` incoming, `1`
outgoing), and a stock hash. Incoming increments the unread count. Hash 0
skips the label and the save mirror. A nonzero hash tries the label hook.
The save mirror runs only when both add and undo are installed.

`VISE::_SMS_SET_REPLIES` takes newline-separated lines, 1..8, each 1..63
bytes. An empty buffer clears the choices. A trailing newline, a blank line,
or a ninth line is refused and the previous choices stay. Replacing the
choices drops queued reply indexes. Messages already sent stay.

`VISE::_SMS_POLL_REPLY` with `choice < 0` returns one queued reply index, or
-1, and the unread count from before the poll, then clears unread. `choice
>= 0` selects that line, appends it as an outgoing message, queues the
index, and does not clear unread. An unknown contact returns -1 and unread
0. A bad index or a full thread returns -1 and does not append.

`VISE::_SMS_CLEAR_THREAD` with a contact undoes that thread's staged saves,
withdraws its published labels, then drops it. Contact 0 does that for every
thread and stops if one undo fails. An unknown contact returns false. Clear
of nothing returns true. Notice labels are withdrawn on shutdown, not on
thread clear.

## Call state

Phases match `UiCallScreen`: idle `0`, ringing `1`, active `2` (connected),
ended `3`.

`VISE::_PHONE_INCOMING_CALL` takes contact, caller, status, flags. Flags must
be 0. An empty status is stored as `Incoming`. From idle or ended it moves
to ringing and returns a new id. From ringing or active it returns id 0 and
does not call show again. The screen hook's id is stored (0 when the hook is
absent). The phase still advances when the screen is not live.

`VISE::_PHONE_CALL_STATE` action `0` polls. Action `1` answers, and only from
ringing: the phase becomes active, the status becomes `Connected`, and the
screen update runs with state 2 when a screen id is held. A hook failure
does not roll the phase back. Any other action is refused.

`VISE::_PHONE_END_CALL` reason `0` hangs up, and only from active. Reason `1`
declines, and only from ringing. Both land on ended and call end when a
screen id was stored. Reason `2` (dismiss) takes that same end from ringing
or active and stops on ended. Dismiss from ended returns to idle and zeroes
the id. A second hangup after ended returns false. Decline from active, and
hangup from ringing, return false and leave the phase alone.

Shutdown while ringing or active calls end, undoes staged saves, withdraws
labels, then blanks the store. Later sends return unavailable.
