local t = astral.i18n.t

local MEBIBYTE = 1024 * 1024

local warned_low = false
local warned_failure_at = nil

local function size_text(bytes)
	return $"{math.floor(bytes / MEBIBYTE)} MB"
end

local function warn(content)
	astral.toasts.warning(t("TITLE"), { content = content, duration = 0 })
end

local function check()
	local storage = astral.client.storage()
	if storage.failed_at and storage.failed_at != warned_failure_at then
		warned_failure_at = storage.failed_at
		warn((t("FAILED"):gsub("{file}", tostring(storage.failed_file or "a file"))))
		return
	end
	if storage.low and not warned_low then
		warned_low = true
		warn((t("LOW"):gsub("{free}", size_text(storage.free or 0))))
	elseif not storage.low then
		warned_low = false
	end
end

check()
astral.events.on(astral.Event.AppForeground, check)
