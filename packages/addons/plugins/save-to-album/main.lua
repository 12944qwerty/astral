local DEFAULT_ALBUM = "Discord"
local t = astral.i18n.t

astral.settings.text("album", t("ALBUM"), DEFAULT_ALBUM, { subtitle = t("ALBUM_SUBTITLE") })

local function album()
	local name = astral.settings.get("album", DEFAULT_ALBUM)
	local trimmed = type(name) == "string" and name:match("^%s*(.-)%s*$") or ""
	return trimmed != "" and trimmed or DEFAULT_ALBUM
end

astral.media.on_save(function(_save, reply)
	reply(nil, { album = album() })
end)
