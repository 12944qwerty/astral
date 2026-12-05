local t = astral.i18n.t

local ACTIVITY_TYPES = { playing = 0, streaming = 1, listening = 2, watching = 3, competing = 5 }
local INSTANCE = 1
local MINUTE_MS = 60000

local activity_section = astral.settings.section(t("ACTIVITY"))
activity_section:text("appId", t("APP_ID"), "", t("APP_ID_SUBTITLE"))
activity_section:text("appName", t("APP_NAME"), "", t("APP_NAME_SUBTITLE"))
activity_section:choice("type", t("TYPE"), {
	astral.settings.option("playing", t("TYPE_PLAYING")),
	astral.settings.option("streaming", t("TYPE_STREAMING")),
	astral.settings.option("listening", t("TYPE_LISTENING")),
	astral.settings.option("watching", t("TYPE_WATCHING")),
	astral.settings.option("competing", t("TYPE_COMPETING")),
}, "playing")
activity_section:text("streamLink", t("STREAM_LINK"), "")
activity_section:text("details", t("DETAILS"), "")
activity_section:text("state", t("STATE"), "")
activity_section:choice("timestamps", t("TIMESTAMPS"), {
	astral.settings.option("none", t("TIMESTAMPS_NONE")),
	astral.settings.option("now", t("TIMESTAMPS_NOW")),
	astral.settings.option("time", t("TIMESTAMPS_TIME")),
}, "now")

local images_section = astral.settings.section(t("IMAGES"))
images_section:text("largeImage", t("LARGE_IMAGE"), "", t("IMAGE_SUBTITLE"))
images_section:text("largeText", t("LARGE_TEXT"), "")
images_section:text("smallImage", t("SMALL_IMAGE"), "", t("IMAGE_SUBTITLE"))
images_section:text("smallText", t("SMALL_TEXT"), "")

local buttons_section = astral.settings.section(t("BUTTONS"))
buttons_section:text("buttonOneText", t("BUTTON_ONE_TEXT"), "")
buttons_section:text("buttonOneUrl", t("BUTTON_ONE_URL"), "")
buttons_section:text("buttonTwoText", t("BUTTON_TWO_TEXT"), "")
buttons_section:text("buttonTwoUrl", t("BUTTON_TWO_URL"), "")

local started_at = astral.time.now_ms()
local resolved = {}
local current = nil

local function value(key)
	local text = astral.settings.values[key]
	return type(text) == "string" and text:match("^%s*(.-)%s*$") or ""
end

local function app_id()
	local id = value("appId")
	return id != "" and id or "0"
end

local function start_of_day(now)
	local hours, minutes = astral.time.iso(now, { local_time = true }):match(" (%d%d):(%d%d)$")
	if not hours then
		return now
	end
	return now - now % MINUTE_MS - (tonumber(hours) * 60 + tonumber(minutes)) * MINUTE_MS
end

local function timestamps(mode)
	if mode == "now" then
		return { start = started_at }
	end
	if mode == "time" then
		return { start = start_of_day(astral.time.now_ms()) }
	end
	return nil
end

local function buttons()
	local labels, urls = {}, {}
	for _, pair in ipairs({ { "buttonOneText", "buttonOneUrl" }, { "buttonTwoText", "buttonTwoUrl" } }) do
		local label, url = value(pair[1]), value(pair[2])
		if label != "" and url != "" then
			labels[#labels + 1] = label
			urls[#urls + 1] = url
		end
	end
	return labels, urls
end

local function assets()
	local found = {}
	local large, small = resolved[value("largeImage")], resolved[value("smallImage")]
	if large then
		found.large_image = large
		found.large_text = value("largeText") != "" and value("largeText") or nil
	end
	if small then
		found.small_image = small
		found.small_text = value("smallText") != "" and value("smallText") or nil
	end
	return next(found) and found or nil
end

local function build_activity()
	local name = value("appName")
	if name == "" then
		return nil
	end
	local kind = astral.settings.values.type or "playing"
	local activity = {
		application_id = app_id(),
		name = name,
		type = ACTIVITY_TYPES[kind] or 0,
		flags = INSTANCE,
		details = value("details") != "" and value("details") or nil,
		state = value("state") != "" and value("state") or nil,
		url = kind == "streaming" and value("streamLink") != "" and value("streamLink") or nil,
		timestamps = timestamps(astral.settings.values.timestamps or "now"),
		assets = assets(),
	}
	local labels, urls = buttons()
	if #labels > 0 then
		activity.buttons = labels
		activity.metadata = { button_urls = urls }
	end
	return activity
end

local function is_mine(activity)
	return type(activity) == "table" and activity.application_id == (current and current.application_id) and activity.name == (current and current.name)
end

local function with_activity(presence)
	if type(presence) != "table" then
		return nil
	end
	local activities = {}
	for _, activity in ipairs(presence.activities or {}) do
		if not is_mine(activity) then
			activities[#activities + 1] = activity
		end
	end
	current = build_activity()
	if current then
		activities[#activities + 1] = current
	end
	presence.activities = activities
	return presence
end

local function publish()
	astral.gateway.resend_presence()
end

local function decode(body)
	local ok, decoded = pcall(astral.json.decode, body or "")
	return ok and decoded or nil
end

local function resolve_external(image)
	astral.discord.request({
		method = "POST",
		path = $"/applications/{app_id()}/external-assets",
		body = { urls = { image } },
	}, function(response)
		local list = response.ok and decode(response.body)
		local path = type(list) == "table" and list[1] and list[1].external_asset_path
		if type(path) == "string" then
			resolved[image] = $"mp:{path}"
			publish()
		end
	end)
end

local function resolve_key(image)
	astral.discord.request({ path = $"/oauth2/applications/{app_id()}/assets" }, function(response)
		local list = response.ok and decode(response.body)
		for _, asset in ipairs(type(list) == "table" and list or {}) do
			if asset.name == image then
				resolved[image] = asset.id
				publish()
				return
			end
		end
	end)
end

local function resolve(image)
	if image == "" or resolved[image] then
		return
	end
	if image:match("^https?://") then
		resolve_external(image)
	elseif app_id() != "0" then
		resolve_key(image)
	end
end

local function refresh()
	resolve(value("largeImage"))
	resolve(value("smallImage"))
	publish()
end

astral.events.on(astral.Event.GatewaySend, function(frame)
	return with_activity(frame.data)
end, { "3" })

for _, key in ipairs({
	"appId",
	"appName",
	"type",
	"streamLink",
	"details",
	"state",
	"timestamps",
	"largeImage",
	"largeText",
	"smallImage",
	"smallText",
	"buttonOneText",
	"buttonOneUrl",
	"buttonTwoText",
	"buttonTwoUrl",
}) do
	astral.settings.on_change(key, refresh)
end

astral.on_stop = function()
	current = nil
	astral.gateway.resend_presence()
end

refresh()
