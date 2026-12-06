local t = astral.i18n.t
local Pill = astral.Pill

local PLATFORMS = { "desktop", "mobile", "web", "embedded", "vr" }
local LABELS = {
	desktop = "PLATFORM_DESKTOP",
	mobile = "PLATFORM_MOBILE",
	web = "PLATFORM_WEB",
	embedded = "PLATFORM_EMBEDDED",
	vr = "PLATFORM_VR",
}
local STATUS_COLORS = {
	online = 0xFF23A55A,
	idle = 0xFFF0B232,
	dnd = 0xFFF23F43,
	offline = 0xFF80848E,
}
local ICON_SIZE = 16
local MEMBER_ROWS = {
	{ id = "channel.details.member:", path = ">>>>+>" },
	{ id = "channel.details.member:", path = ">+>" },
}
local PROFILE_NAME = { id = "Avatar", path = "^^^^^>+" }
local PROFILE_GAP = 6
local MAX_TRACKED = 4096

local section = astral.settings.section(t("SHOW_INDICATORS"))
section:switch("memberList", t("MEMBER_LIST"), true, t("MEMBER_LIST_SUBTITLE"))
section:switch("profiles", t("PROFILES"), true, t("PROFILES_SUBTITLE"))
section:switch("messages", t("MESSAGES"), true, t("MESSAGES_SUBTITLE"))
astral.settings
	.section(t("STATUS"))
	:switch("colorMobileIndicator", t("COLOR_MOBILE_INDICATOR"), false, t("COLOR_MOBILE_INDICATOR_SUBTITLE"))

local presences, tracked = {}, 0

local function remember(user_id, client_status)
	if type(user_id) != "string" or type(client_status) != "table" then
		return
	end
	if presences[user_id] == nil then
		if tracked >= MAX_TRACKED then
			presences, tracked = {}, 0
		end
		tracked += 1
	end
	local statuses = {}
	for _, platform in ipairs(PLATFORMS) do
		local status = client_status[platform]
		if type(status) == "string" and status != "offline" then
			statuses[#statuses + 1] = { platform = platform, status = status }
		end
	end
	presences[user_id] = statuses
end

local function remember_entry(entry)
	if type(entry) != "table" then
		return
	end
	local user_id = entry.user_id or (type(entry.user) == "table" and entry.user.id)
	remember(user_id, entry.client_status)
end

local function remember_merged(merged)
	if type(merged) != "table" then
		return
	end
	for _, friend in ipairs(merged.friends or {}) do
		remember_entry(friend)
	end
	for _, guild in ipairs(merged.guilds or {}) do
		for _position, presence in ipairs(type(guild) == "table" and guild or {}) do
			remember_entry(presence)
		end
	end
end

local function remember_sessions(user_id, sessions)
	local client_status = {}
	for _, session in ipairs(type(sessions) == "table" and sessions or {}) do
		local info = type(session) == "table" and session.client_info
		local client = type(info) == "table" and info.client or nil
		if type(client) == "string" and LABELS[client] and type(session.status) == "string" then
			client_status[client] = session.status
		end
	end
	remember(user_id, client_status)
end

local function show_mobile(entry)
	local client_status = type(entry) == "table" and entry.client_status
	if type(client_status) != "table" then
		return false
	end
	local mobile = client_status.mobile
	if (mobile != "idle" and mobile != "dnd") or client_status.desktop == "online" then
		return false
	end
	client_status.mobile = "online"
	return true
end

local function show_mobile_merged(merged)
	local changed = false
	if type(merged) != "table" then
		return false
	end
	for _, friend in ipairs(merged.friends or {}) do
		changed = show_mobile(friend) or changed
	end
	for _, guild in ipairs(merged.guilds or {}) do
		for _position, presence in ipairs(type(guild) == "table" and guild or {}) do
			changed = show_mobile(presence) or changed
		end
	end
	return changed
end

local function color_mobile(event, data)
	if astral.settings.values.colorMobileIndicator != true then
		return false
	end
	if event.type == "READY" or event.type == "READY_SUPPLEMENTAL" then
		return show_mobile_merged(data.merged_presences)
	elseif event.type == "PRESENCE_UPDATE" then
		return show_mobile(data)
	end
	return false
end

local me

astral.events.on(astral.Event.Gateway, function(event)
	local data = type(event.data) == "table" and event.data or {}
	if event.type == "READY" then
		me = type(data.user) == "table" and data.user.id or me
		remember_merged(data.merged_presences)
		remember_sessions(me, data.sessions)
	elseif event.type == "READY_SUPPLEMENTAL" then
		remember_merged(data.merged_presences)
	elseif event.type == "SESSIONS_REPLACE" then
		remember_sessions(me, data)
	else
		remember_entry(data)
	end
	astral.ui.refresh()
	return color_mobile(event, data) and data or nil
end, { "READY", "READY_SUPPLEMENTAL", "PRESENCE_UPDATE", "SESSIONS_REPLACE" })

local function icon_path(platform)
	return $"assets/{platform}.png"
end

local function platform_names(entries)
	local names = {}
	for _, entry in ipairs(entries) do
		names[#names + 1] = t(LABELS[entry.platform])
	end
	return table.concat(names, t("LIST_SEPARATOR"))
end

astral.ui.decorate(astral.Target.MessageAuthor, function(node)
	if astral.settings.values.messages == false or not node.user_id then
		return nil
	end
	local entries = presences[node.user_id] or {}
	if #entries == 0 then
		return nil
	end
	return Pill("• " .. platform_names(entries)):shaped(astral.Shape.Text)
end)

local function member_icons(node)
	if astral.settings.values.memberList == false then
		return nil
	end
	local nodes = {}
	for _, entry in ipairs(presences[node.key] or {}) do
		nodes[#nodes + 1] = {
			type = astral.InsertNodeType.Image,
			icon = icon_path(entry.platform),
			color = STATUS_COLORS[entry.status] or STATUS_COLORS.offline,
			width = ICON_SIZE,
			height = ICON_SIZE,
			margin = { 4, 0, 0, 0 },
		}
	end
	return #nodes > 0 and nodes or nil
end

local profile_user

astral.ui.relabel(astral.Target.ProfileName, function(node)
	if node.user_id and node.user_id != profile_user then
		profile_user = node.user_id
		astral.time.after(0, astral.ui.refresh)
	end
	return nil
end)

astral.ui.insert(PROFILE_NAME, function()
	if astral.settings.values.profiles == false or not profile_user then
		return nil
	end
	local icons = member_icons({ key = profile_user })
	if not icons then
		return nil
	end
	icons[1].margin = { 0, 0, 0, 0 }
	return {
		type = astral.InsertNodeType.View,
		row = true,
		align = astral.Align.Center,
		margin = { 0, PROFILE_GAP, 0, 0 },
		children = icons,
	}
end)

for _, row in ipairs(MEMBER_ROWS) do
	astral.ui.insert(row, member_icons)
end

for _, key in ipairs({ "memberList", "profiles", "messages" }) do
	astral.settings.on_change(key, function()
		astral.ui.refresh()
	end)
end
