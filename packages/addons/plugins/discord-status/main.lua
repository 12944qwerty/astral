local t = astral.i18n.t

local SUMMARY_URL = "https://discordstatus.com/api/v2/summary.json"
local CHECK_INTERVAL_MS = 5 * 60000
local FIRST_CHECK_MS = 15000
local TOAST_MS = 15000
local KEPT_IDS = 20
local ANNOUNCED_KEY = "announced"
local MINOR_IMPACTS = { none = true, minor = true }

astral.settings.switch("minor", t("MINOR"), false, { subtitle = t("MINOR_SUBTITLE") })

local function announced()
	local stored = astral.storage.get(ANNOUNCED_KEY)
	return type(stored) == "table" and stored or {}
end

local function remember(ids, incidents)
	local kept = {}
	for _, incident in ipairs(incidents) do
		kept[#kept + 1] = incident.id
	end
	for _, id in ipairs(ids) do
		if #kept >= KEPT_IDS then
			break
		end
		kept[#kept + 1] = id
	end
	astral.storage.set(ANNOUNCED_KEY, kept)
end

local function valid(incident)
	if type(incident) ~= "table" then
		return false
	end
	for _, field in ipairs({ "id", "name", "status", "impact", "shortlink" }) do
		if type(incident[field]) ~= "string" then
			return false
		end
	end
	return true
end

local function contains(ids, wanted)
	for _, id in ipairs(ids) do
		if id == wanted then
			return true
		end
	end
	return false
end

local function new_incidents(payload, ids)
	local minor = astral.settings.values.minor == true
	local found = {}
	for _, incident in ipairs(type(payload) == "table" and payload.incidents or {}) do
		if valid(incident) and not contains(ids, incident.id) and (minor or not MINOR_IMPACTS[incident.impact]) then
			found[#found + 1] = incident
		end
	end
	return found
end

local function announce(incident)
	astral.toasts.show({
		title = t("OUTAGE_TITLE"),
		content = t("OUTAGE_BODY", { name = incident.name, status = incident.status }),
		icon = "res://ic_mana_warning",
		duration = TOAST_MS,
		buttons = {
			{
				content = t("OUTAGE_DETAILS"),
				variant = "secondary",
				on_press = function()
					astral.ui.open(incident.shortlink)
				end,
			},
		},
	})
end

local function check()
	astral.net.request({ url = SUMMARY_URL }, function(response)
		if response.status ~= 200 or type(response.json) ~= "table" then
			astral.log("Failed to check discordstatus.com: HTTP " .. tostring(response.status))
			return
		end
		local ids = announced()
		local incidents = new_incidents(response.json, ids)
		if #incidents == 0 then
			return
		end
		for _, incident in ipairs(incidents) do
			announce(incident)
		end
		remember(ids, incidents)
	end)
end

astral.time.after(FIRST_CHECK_MS, check)
astral.time.every(CHECK_INTERVAL_MS, check)
astral.events.on(astral.Event.AppForeground, check)
