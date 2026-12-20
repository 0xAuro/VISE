--!strict
-- Phone contact, 2-way SMS, and a linked Social Feed profile.
-- Contact Leti (`leti_vice` / `@leti_vice`). Four seconds after load she
-- notifies and texts with three replies; each reply gets a follow-up text.
-- VISE Menu: Extensions & Custom Menus -> "Test: Phone & Social".

local PhoneComms = require("phone_comms")
local SocialFeed = require("social_feed")
local MenuBridge = require("menu_bridge")

local function now_seconds(): number
    local ok, value = pcall(function()
        return vise.time.now()
    end)
    if ok and type(value) == "number" then
        return value
    end
    return 0
end

SocialFeed.configure({
    title = "Snapmatic",
    accent = { 0.93, 0.22, 0.55, 1 },
    card_style = "photo",
    max_visible_comments = 2,
    persist = false,
    mod_id = "test_contact_sms",
    icon_path = "examples/ui_kit_examples/icon_heart.png",
    player = { id = "jason", handle = "jason", name = "Jason" },
    tabs = {
        { id = "for_you", label = "For You", kind = "all" },
        { id = "following", label = "Following", kind = "following" },
    },
})

local leti = PhoneComms.contact({
    id = "leti_vice",
    name = "Leti",
    subtitle = "@leti_vice",
    color = { 255, 45, 168 },
    on_call = function(contact)
        contact:start_call({
            lines = {
                { text = "You called. Talk to me.", delay_ms = 700 },
            },
        })
    end,
})

PhoneComms.mount_messages_app({ id = "test_leti_messages", label = "Messages" })

local profile = SocialFeed.profile({
    id = "leti_vice",
    handle = "@leti_vice",
    name = "Leti",
    bio = "Ocean Drive, neon still on. Vice City.",
    avatar = "examples/ui_kit_examples/contact.png",
    banner = "examples/ui_kit_examples/banner.png",
    verified = true,
    followers = 2401,
    following = 88,
})

if profile ~= nil then
    profile:post({
        id = "neon_drive",
        image = "examples/ui_kit_examples/sky_night.png",
        caption = "Neon on the jacket, copper on the water. Don't be late.",
        location = "Ocean Drive",
        timestamp = now_seconds() - 600,
        likes = 128,
        comments = {
            { author_handle = "@leti_vice", author_name = "Leti", text = "The jacket stays on.", verified = true },
            { author_handle = "jason", author_name = "Jason", text = "Save me a spot on the wall." },
        },
        reply_choices = { "On my way", "That jacket though", "Ocean Drive" },
    })
end

SocialFeed.mount()

local function sms_replies(): { any }
    return {
        { id = "here", label = "I'm here", response = "Good. Don't vanish on me.", delay_ms = 700 },
        { id = "later", label = "Give me a minute", response = "One minute. Then I call.", delay_ms = 700 },
        { id = "where", label = "Where are you?", response = "Ocean Drive. The neon is still on.", delay_ms = 700 },
    }
end

local function send_sms_and_notify()
    if leti == nil then
        return
    end
    leti:notify("You up?")
    leti:send_text("Neon's on. You coming out?", {
        replies = sms_replies(),
    })
    leti:open_thread()
end

local function incoming_call()
    if leti == nil then
        return
    end
    leti:call_incoming({
        timeout_ms = 14000,
        lines = {
            { text = "Pick up. It's Leti.", delay_ms = 400 },
        },
        missed_text = "You missed me. Text back.",
    })
end

local extra_posts = 0
local function new_social_post()
    if profile == nil then
        return
    end
    extra_posts += 1
    profile:post({
        id = "leti_extra_" .. tostring(extra_posts),
        image = "examples/ui_kit_examples/sky_sunset.png",
        caption = "Still out. The grid looks poured from a glass.",
        location = "Vice City",
        timestamp = now_seconds(),
        likes = 12,
        comments = {
            { author_handle = "@leti_vice", author_name = "Leti", text = "Come through.", verified = true },
        },
        reply_choices = { "Coming", "Later", "Where?" },
    })
    SocialFeed.open()
end

if leti ~= nil then
    vise.timer.after(4000, send_sms_and_notify)
end

local bridge = MenuBridge.new()
local page = bridge:add_menu(
    "test_phone_social",
    "Test: Phone & Social",
    "Leti SMS, calls, and the linked feed."
)
page:add_action("send_sms", "Send SMS + Notif", "Notify Leti and open a 3-reply text.", send_sms_and_notify)
page:add_action("incoming_call", "Incoming Call", "Leti rings the phone.", incoming_call)
page:add_action("open_messages", "Open Messages Hub", "Open the Messages hub.", function()
    PhoneComms.open_messages()
end)
page:add_action("open_feed", "Open Social Feed", "Open the Snapmatic feed.", function()
    SocialFeed.open()
end)
page:add_action("new_post", "New Social Post", "Publish another photo post.", new_social_post)
bridge:sync(true)

local linked = false
local sync_accum = 0.0

vise.on_tick(function(dt: number)
    bridge:poll()
    local step = if dt > 0.0 and dt < 0.25 then dt else (1.0 / 60.0)
    sync_accum += step
    if bridge:is_dirty() and sync_accum >= 0.25 then
        sync_accum = 0.0
        bridge:sync(false)
    end
    if not linked and profile ~= nil and leti ~= nil and type(leti.native_id) == "number" then
        if profile:link_contact(leti.native_id) then
            linked = true
            vise.log("test phone: linked @leti_vice")
        end
    end
    SocialFeed.tick(dt)
end)

vise.ui.on_hud(function()
    SocialFeed.draw()
end)

vise.on_unload(function(_reason: string)
    PhoneComms.clear()
    SocialFeed.unmount()
    local menu = (vise :: any).menu
    if type(menu) == "table" and type(menu.sync) == "function" then
        pcall(menu.sync, '{"menus":[]}')
    end
end)

vise.log("test phone: Leti (@leti_vice) is in Contacts. SMS in 4s. Menu: Test: Phone & Social.")
