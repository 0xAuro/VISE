# Phone notifications, SMS threads, and incoming calls (1.0.2.1)

## Live checks on victory-amd.exe 1.0.2.1

The following checks used the mapped image, read-only VM inspection, extracted
phone XML, and DevBridge native calls. RVAs are relative to the live image.
The probes exercised individual natives on the running build. The new DLL
was tested offline.

### Call route and handset

`UIAPPS::_PUSH_UI_NAVIGATION` at `0x044CCD60` copies 20 inline bytes from
three cells (`u64,u64,i32`) through `0x044D0F90` to `0x02318F60`.
`0x023291F0` initializes the request. The app hash starts at byte 0.
The internal queue record adds `-1` at `+0x14` and zero at `+0x18`
(`0x02309DD0`). These two values fall outside the input. The role of bytes
`0x04..0x13` in selecting a phone route remains unknown.

The game accepted `(0xC44A10D7, 0, 0)`. The phone controller byte at
`+0x3A` changed from 1 to 2. The home and call models remained unregistered
and the screenshot showed no phone UI. The live app table contained 13
entries and no direct call entry. XML 000785 and the live graph put
`to_app_calls` (`0x33AC4916`) on `phone_launcher` (`0xDAF7463E`).
It targets `app_calls` (`0x317631A1`). XML 000985 leads to
`SCRN_App_Calls` (`0x56D7EC50`). XML 000175 uses one changing call icon.
No independent duration field or pair of answer and decline events was
identified. See the [Contacts analysis](phone-contacts-1.0.2.1.md) for
the script controller's selection requirements.

The live `UiCallScreen` descriptor matches resource `0x31DD38` (payload
`0x58`). Add 8 bytes to the VM offsets below for the object header.
MOBILE takes a two-cell ped handle. CREATE reads state at argument byte
`0x18` and model at `0x30`. Screenshots confirmed looking at the handset
(4, with transient 5) and holding it to the ear (7). Lowering (8) and
destroying the task returned the ped to idle (-1). The Luau prompts use
the native group API independently of screen registration.

### Notifications and sound

The provider binding `0x82EA56E5` resolved to class `0x16978FA7`
(resource `0x3A0260`). Its list at object `+0x28` was empty.
XML 000136 and class metadata identify `CondensedMessage` discriminator
`0xE6C53148`, class `0x4C7E4923`, resource `0x385498`, payload `0x68`.
Object offsets include the header.

| Field | Offset |
| --- | --- |
| `_uId` | `0x08` |
| `_headerText` | `0x14` |
| `_dynamicContentList` | `0x28` |
| `_appTiledTextureId` | `0x30` |
| `_contactTiledTextureId` | `0x38` |
| `_enterAnimationType` | `0x68` |

No live instance was observed to verify nested content construction, GC
ownership or the animation enum. The implementation keeps the native Type 12
card. A DevBridge screenshot confirmed the sender and message in the upper
right. That probe omitted the avatar.

The string at RVA `0x0677A662` identifies `Phone_SoundSet_Default`
(`0x028C8633`). Its category 1 dictionary contains 33 entries.
`_AUDIO_SOUNDBANK_CREATE` resolved the bank. Each cue passed the membership,
prepared and playing checks. The engine accepted voice handle zero.

| Cue | Hash | Observed playback |
| --- | --- | --- |
| `notification` | `0x175D347A` | Playing at 0.77 s, finished by 1.77 s |
| `phone_default_ring` | `0xE078DA14` | Playing at 1.77 s, stopped explicitly |
| `hang_up` | `0xC45824E7` | Playing at 0.12 s, finished by 0.77 s |

The zeroed options struct starts with an 8-byte header followed by a
16-byte-aligned payload. PLAY reads an aligned vector at payload `+0x20`.
The notification also played when prepared and started in one eval.
These checks measure engine playback only. No connect cue was verified.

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
is required. Seconds stay in 0..60. The production phone notify hook uses a
four-second Type 12 card and requests the notification cue for the SMS flag.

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
