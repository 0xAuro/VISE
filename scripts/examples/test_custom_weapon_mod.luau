--!strict
-- Standalone custom weapon (`scripts/examples/test_custom_weapon_mod.luau`)
-- Clones the stock Klose K17 pistol (weaponspec_pistol_polymer_default,
-- catalog 0x5875B5DC) when vise.weapon.register is present. Gives, equips,
-- and loads ammo 3 seconds after load.
-- VISE Menu: Extensions & Custom Menus -> "Test: Custom Weapon".

local MenuBridge = require("menu_bridge")

local WEAPON_LABEL = "VISE Neon Pulse Pistol"
local WEAPON_NAME = "weapon_pistol_neon_pulse"
local SPEC_NAME = "weaponspec_pistol_neon_pulse_default"
local TEMPLATE = "weaponspec_pistol_polymer_default"
local ICON_TEXTURE = "weaponspec_pistol_polymer_default"
local AMMO = 120

local registration: any = nil
local refused = false
local logged_idle = false
local give_requested = false
local equip_requested = false
local ammo_requested = false

local function weapon_api(): any
    local root = vise :: any
    local api = root.weapon
    if type(api) ~= "table" then
        return nil
    end
    return api
end

local function hex32(value: any): string
    if type(value) ~= "number" then
        return "0x00000000"
    end
    return string.format("0x%08X", value)
end

local function try_register(): boolean
    if registration ~= nil or refused then
        return registration ~= nil
    end
    local api = weapon_api()
    if api == nil or type(api.can_register) ~= "function" or type(api.register) ~= "function" then
        if not logged_idle then
            logged_idle = true
            vise.log("test_custom_weapon: vise.weapon.register is not available")
        end
        return false
    end
    if api.can_register() ~= true then
        if not logged_idle then
            logged_idle = true
            vise.log("test_custom_weapon: weapon catalogs are not ready yet")
        end
        return false
    end
    local ok, info = api.register({
        name = WEAPON_NAME,
        spec = SPEC_NAME,
        template = TEMPLATE,
        label = WEAPON_LABEL,
        icon = ICON_TEXTURE,
        droppable = true,
    })
    if not ok then
        refused = true
        vise.log("test_custom_weapon: register refused (" .. tostring(info) .. ")")
        return false
    end
    registration = info
    vise.log(string.format(
        "test_custom_weapon: %s (%s / %s) registered from %s / %s (icon swapped %s)",
        WEAPON_LABEL,
        WEAPON_NAME,
        SPEC_NAME,
        hex32(info.template_weapon_hash),
        hex32(info.template_spec_hash),
        tostring(info.icon_swapped)
    ))
    return true
end

local function player_ped(): any
    if not vise.native.available() then
        return nil
    end
    local ok_ped, ped = pcall(vise.native.call, "PLAYER::PLAYER_PED_ID", "->h")
    if ok_ped and vise.native.handle_valid(ped) then
        return ped
    end
    return nil
end

local function item_hash(): number?
    if type(registration) ~= "table" then
        return nil
    end
    local hash = registration.item_hash
    if type(hash) == "number" and hash ~= 0 then
        return hash
    end
    hash = registration.weapon_hash
    if type(hash) == "number" and hash ~= 0 then
        return hash
    end
    return nil
end

local function weapon_hash(): number?
    if type(registration) == "table" and type(registration.weapon_hash) == "number" and registration.weapon_hash ~= 0 then
        return registration.weapon_hash
    end
    local hashed = vise.joaat(WEAPON_NAME)
    if type(hashed) == "number" and hashed ~= 0 then
        return hashed
    end
    return item_hash()
end

local function give_and_equip()
    if not try_register() then
        give_requested = true
        return
    end
    local ped = player_ped()
    local hash = item_hash()
    if ped == nil or hash == nil then
        give_requested = true
        return
    end
    local ok_give, result = pcall(
        vise.native.call,
        "VISE::_GIVE_ITEM_TO_PED",
        "h,u32,i32,i32->i32",
        ped,
        hash,
        1,
        2
    )
    vise.log(string.format(
        "test_custom_weapon: give %s -> %s",
        WEAPON_LABEL,
        tostring(ok_give and result or false)
    ))
    give_requested = false
    equip_requested = true
    ammo_requested = true
end

local function equip_current()
    local ped = player_ped()
    local hash = weapon_hash()
    if ped == nil or hash == nil then
        return
    end
    local ok_has, has = pcall(
        vise.native.call,
        "WEAPON::HAS_PED_GOT_WEAPON",
        "h,u32,i32,b->b",
        ped,
        hash,
        0,
        false
    )
    if not ok_has or has ~= true then
        return
    end
    pcall(
        vise.native.call,
        "WEAPON::SET_CURRENT_PED_WEAPON",
        "h,u32,b,i32,b,b,i32->",
        ped,
        hash,
        true,
        0,
        false,
        false,
        0
    )
    equip_requested = false
    vise.log("test_custom_weapon: equipped " .. WEAPON_LABEL)
end

local function refill_ammo()
    local ped = player_ped()
    if ped == nil then
        ammo_requested = true
        return
    end
    local guid = buffer.create(16)
    local ok_guid, got = pcall(
        vise.native.call,
        "WEAPON::_GET_CURRENT_PED_WEAPON_GUID",
        "h,buf->b",
        ped,
        guid
    )
    if not ok_guid or got ~= true then
        ammo_requested = true
        return
    end
    local ok_ammo, ammo = pcall(
        vise.native.call,
        "WEAPON::SET_AMMO_IN_CLIP",
        "h,buf,i32->b",
        ped,
        guid,
        AMMO
    )
    if ok_ammo and ammo == true then
        ammo_requested = false
        vise.log(string.format("test_custom_weapon: %s ammo %d", WEAPON_LABEL, AMMO))
    else
        ammo_requested = true
    end
end

vise.timer.after(3000, give_and_equip)

local bridge = MenuBridge.new()
local page = bridge:add_menu(
    "test_custom_weapon",
    "Test: Custom Weapon",
    "Neon Pulse Pistol, cloned from the Klose K17."
)
page:add_action("give_equip", "Give & Equip", "Give the pistol and put it in hand.", give_and_equip)
page:add_action("refill", "Refill Ammo", "Fill the equipped clip.", function()
    ammo_requested = true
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
    if registration == nil and not refused then
        try_register()
    end
    if give_requested then
        give_and_equip()
    end
    if equip_requested then
        equip_current()
    end
    if ammo_requested then
        refill_ammo()
    end
end)

vise.on_unload(function(_reason: string)
    local menu = (vise :: any).menu
    if type(menu) == "table" and type(menu.sync) == "function" then
        pcall(menu.sync, '{"menus":[]}')
    end
    vise.log("test_custom_weapon: unloaded " .. WEAPON_LABEL)
end)

vise.log("test_custom_weapon: " .. WEAPON_LABEL .. " gives in 3s. Menu: Test: Custom Weapon.")
