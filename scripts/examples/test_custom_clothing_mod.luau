--!strict
-- Custom gloves in the game wardrobe and clothing stores.
-- Mesh is the stock glove wardrobe_shop_demo.luau already draws (0x20F4D4A8).
-- A new model needs its own item record. Price 0 lists it for free.
-- Section "VISE Neon Gloves" creates a dedicated section under the wardrobe
-- and lists the item in the clothing store.
-- VISE Menu: Extensions & Custom Menus -> "Test: Custom Clothing".

local WardrobeShop = require("wardrobe_shop")
local MenuBridge = require("menu_bridge")

local ITEM_ID = "vise_neon_vice_gloves"
local ITEM_NAME = "VISE Neon Vice Gloves"
local CATEGORY = "VISE Neon Gloves"
local TEMPLATE = 0x20F4D4A8 -- verified 1.0.2.1 glove model the wardrobe draws

-- plugins/vise-menu/src/world_poi_catalog.hpp
local CLOTHING_STORE = { name = "Suburban", x = -548.40, y = -45.00, z = 5.80 }
local WARDROBE_SPOT = { name = "Jason's House", x = -2351.60, y = -5522.80, z = 8.40 }

local function location_line(): string
    return string.format(
        "%s | category %s | template 0x%08X | wardrobe %s (%.2f, %.2f, %.2f) | clothing store %s (%.2f, %.2f, %.2f)",
        ITEM_NAME,
        CATEGORY,
        TEMPLATE,
        WARDROBE_SPOT.name,
        WARDROBE_SPOT.x,
        WARDROBE_SPOT.y,
        WARDROBE_SPOT.z,
        CLOTHING_STORE.name,
        CLOTHING_STORE.x,
        CLOTHING_STORE.y,
        CLOTHING_STORE.z
    )
end

local registered, item_or_err = WardrobeShop.register_item({
    id = ITEM_ID,
    name = ITEM_NAME,
    label = ITEM_NAME,
    description = ITEM_NAME,
    template = TEMPLATE,
    section = CATEGORY,
    price = 0,
    protagonist = "both",
})

local store_ok, store_or_err = WardrobeShop.register_store({
    id = "vise_neon_vice",
    name = ITEM_NAME,
    items = { ITEM_ID },
    prices = { vise_neon_vice_gloves = 0 },
    section = CATEGORY,
    counter = {
        x = CLOTHING_STORE.x,
        y = CLOTHING_STORE.y,
        z = CLOTHING_STORE.z,
        max_dist = 0,
    },
})

vise.log(location_line())
vise.log(string.format(
    "test clothing: item=%s (%s) store=%s (%s)",
    tostring(registered),
    tostring(if registered then ITEM_NAME else item_or_err),
    tostring(store_ok),
    tostring(if store_ok then "Suburban" else store_or_err)
))

local pending: { x: number, y: number, z: number, label: string }? = nil

local function queue_teleport(spot: { name: string, x: number, y: number, z: number })
    pending = { x = spot.x, y = spot.y, z = spot.z, label = spot.name }
end

local function equip_now()
    local ok, result = WardrobeShop.equip_item(ITEM_ID)
    vise.log(string.format("test clothing: equip %s -> %s", ITEM_NAME, tostring(ok and result or result)))
end

local bridge = MenuBridge.new()
local page = bridge:add_menu(
    "test_custom_clothing",
    "Test: Custom Clothing",
    "VISE Neon Vice Gloves in wardrobe and Suburban."
)
page:add_action("open_store", "Open Store Menu Now", "Open the native clothing store menu for this pack.", function()
    local ok, err = WardrobeShop.open_store("vise_neon_vice")
    vise.log(string.format("test clothing: open_store -> %s (%s)", tostring(ok), tostring(err or "ok")))
end)
page:add_action("tp_store", "Teleport to Clothing Store", "Suburban clothing store (-548.4, -45.0, 5.8).", function()
    queue_teleport(CLOTHING_STORE)
end)
page:add_action("tp_wardrobe", "Teleport to Wardrobe", "Jason's House safehouse (-2351.6, -5522.8, 8.4).", function()
    queue_teleport(WARDROBE_SPOT)
end)
page:add_action("equip", "Equip Now", "Grant and equip VISE Neon Vice Gloves.", equip_now)
page:add_action("log_location", "Log Exact Location & Category", "Print name, category, and both spots.", function()
    vise.log(location_line())
end)
bridge:sync(true)

local sync_accum = 0.0

vise.on_tick(function(dt: number)
    bridge:poll()
    local step = if dt > 0.0 and dt < 0.25 then dt else (1.0 / 60.0)
    sync_accum += step
    if bridge:is_dirty() and sync_accum >= 0.25 then
        sync_accum = 0.0
        bridge:sync(false)
    end
    local spot = pending
    if spot == nil or not vise.native.available() then
        return
    end
    local ok_ped, ped = pcall(vise.native.call, "PLAYER::PLAYER_PED_ID", "->h")
    if not ok_ped or not vise.native.handle_valid(ped) then
        return
    end
    pcall(vise.native.call, "STREAMING::REQUEST_COLLISION_AT_COORD", "v3->", spot.x, spot.y, spot.z)
    local moved = pcall(
        vise.native.call,
        "ENTITY::SET_ENTITY_COORDS_NO_OFFSET",
        "h,v3,b,b,b,f32->",
        ped,
        spot.x,
        spot.y,
        spot.z,
        false,
        false,
        false,
        0.0
    )
    if moved then
        pending = nil
        vise.log(string.format("test clothing: teleported to %s", spot.label))
    end
end)

vise.on_unload(function(_reason: string)
    WardrobeShop.cleanup()
    local menu = (vise :: any).menu
    if type(menu) == "table" and type(menu.sync) == "function" then
        pcall(menu.sync, '{"menus":[]}')
    end
end)
