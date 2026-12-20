--!strict
-- Native 3D Phone Contact, Notification, 2-Way SMS, Calls & Linked Social Feed test mod.
-- Waits until the player is actually spawned in-world (never pops anything on Account Picker!).
--   * Contacts app (native 3D phone): "Leti" (@leti_vice) — callable!
--   * 3D Phone home screen: "Messages" & "Snapmatic" app tiles (only draw inside the 3D phone when open!)
--   * 4s after spawning in-world: fires a native notification + queues Leti's 2-way SMS (3 replies).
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

local function is_in_world(): boolean
    if not vise.native.available() then
        return false
    end
    local ok_ped, ped = pcall(vise.native.call, "PLAYER::PLAYER_PED_ID", "->h")
    if not ok_ped or not vise.native.handle_valid(ped) then
        return false
    end
    local ok_pos, x, y, z = pcall(vise.native.call, "ENTITY::GET_ENTITY_COORDS", "h,b->v3", ped, true)
    if not ok_pos or type(x) ~= "number" or type(y) ~= "number" or type(z) ~= "number" then
        return false
    end
    if math.abs(x) < 0.01 and math.abs(y) < 0.01 and math.abs(z) < 0.01 then
        return false
    end
    local ok_fade, faded = pcall(vise.native.call, "CAMERA::IS_SCREEN_FADED_OUT", "->b")
    if ok_fade and faded == true then
        return false
    end
    return true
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
    leti:notify("Neon's on. Open Phone -> Messages to reply.")
    leti:send_text("Neon's on. You coming out?", {
        replies = sms_replies(),
    })
    vise.log("test phone: sent SMS + native notification from Leti (open Phone -> Messages).")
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
    if leti ~= nil then
        leti:notify("New Snapmatic post from @leti_vice! Open Phone -> Snapmatic.")
    end
end

local bridge = MenuBridge.new()
local page = bridge:add_menu(
    "test_phone_social",
    "Test: Phone & Social",
    "Leti contact in 3D Phone, Messages & Snapmatic apps."
)
page:add_action("sms", "Send Test SMS + Notif", "Send a native notification and 2-way SMS from Leti.", send_sms_and_notify)
page:add_action("call", "Trigger Incoming Call", "Start an incoming call from Leti.", incoming_call)
page:add_action("hub", "Open Messages Hub (with Phone open)", "Open Messages inside the 3D phone.", function()
    PhoneComms.open_hub()
end)
page:add_action("social", "Open Snapmatic (with Phone open)", "Open Snapmatic inside the 3D phone.", function()
    SocialFeed.open()
end)
page:add_action("post", "Publish New Social Post", "Add another photo post from @leti_vice.", new_social_post)
bridge:sync(true)

local sync_accum = 0.0
local world_ready_sec = 0.0
local sent_welcome = false

vise.on_tick(function(dt: number)
    bridge:poll()
    local step = if dt > 0.0 and dt < 0.25 then dt else (1.0 / 60.0)
    sync_accum += step
    if bridge:is_dirty() and sync_accum >= 0.25 then
        sync_accum = 0.0
        bridge:sync(false)
    end
    if not sent_welcome and leti ~= nil then
        if is_in_world() then
            world_ready_sec += step
            if world_ready_sec >= 4.0 then
                sent_welcome = true
                send_sms_and_notify()
            end
        else
            world_ready_sec = 0.0
        end
    end
end)

vise.on_unload(function(_reason: string)
    SocialFeed.unmount()
    PhoneComms.clear()
    local menu = (vise :: any).menu
    if type(menu) == "table" and type(menu.sync) == "function" then
        pcall(menu.sync, '{"menus":[]}')
    end
end)

vise.log("test phone: waiting for in-world spawn; Leti is in 3D Phone Contacts, Messages & Snapmatic on home screen.")
