local function t(key, variables)
	local text = astral.i18n.t(key)
	for name, value in pairs(variables or {}) do
		text = text:gsub("{" .. name .. "}", function()
			return value
		end)
	end
	return text
end

local function raw_record(node)
	local message = astral.discord.raw_message(node.channel_id, node.message_id)
	if message then
		return message
	end
	return node:message()
end

local ICON = "res://astral_code"

local function sheet_for(record, kind)
	local content = kind == "MESSAGE" and type(record.content) == "string" and record.content or ""
	local data = astral.json.encode(record, { indent = 2 })
	local type_name = t("TYPE_" .. kind)
	local items = {}
	if content ~= "" then
		items[#items + 1] = { type = astral.SheetItemType.Heading, text = t("MESSAGE_CONTENT") }
		items[#items + 1] = { type = astral.SheetItemType.Code, text = content }
		items[#items + 1] = { type = astral.SheetItemType.Heading, text = t("MESSAGE_DATA") }
	end
	items[#items + 1] = { type = astral.SheetItemType.Code, text = data, fill = true }
	local buttons = { { label = t("COPY_DATA"), action = "copy_data", style = astral.ButtonStyle.Primary } }
	if content ~= "" then
		buttons[#buttons + 1] = { label = t("COPY_CONTENT"), action = "copy_content" }
	end
	buttons[#buttons + 1] = { label = t("CLOSE"), action = "close" }
	items[#items + 1] = { type = astral.SheetItemType.Buttons, buttons = buttons }
	return { title = t("RAW_TITLE", { type = type_name }), expanded = true, items = items }, data, content, type_name
end

local function show_raw(record, kind)
	local spec, data, content, type_name = sheet_for(record, kind)
	local sheet
	sheet = astral.ui.sheet(spec, function(action)
		if action == "copy_data" then
			astral.ui.copy(data)
			astral.ui.toast(t("VIEW_RAW"), t("DATA_COPIED", { type = type_name }))
		elseif action == "copy_content" then
			astral.ui.copy(content)
			astral.ui.toast(t("VIEW_RAW"), t("CONTENT_COPIED"))
		elseif action == "close" then
			sheet:close()
		end
	end)
end

local function request_raw(path, kind)
	astral.discord.request({ path = path }, function(response)
		local ok, record = pcall(astral.json.decode, response.body or "")
		if response.ok and ok and type(record) == "table" then
			show_raw(record, kind)
		else
			astral.ui.toast(t("VIEW_RAW"), t("DATA_UNAVAILABLE"))
		end
	end)
end

astral.ui.message_action(t("VIEW_RAW"), function(node)
	local record = raw_record(node)
	if record then
		show_raw(record, "MESSAGE")
	else
		astral.ui.toast(t("VIEW_RAW"), t("DATA_UNAVAILABLE"))
	end
end, { icon = ICON, keep_menu = true })

astral.ui.menu_action(t("VIEW_RAW_CHANNEL"), function(menu)
	request_raw("/channels/" .. menu.channel_id, "CHANNEL")
end, {
	icon = ICON,
	keep_menu = true,
	when = function(menu)
		return menu.channel_id ~= nil
	end,
})

astral.ui.menu_action(t("VIEW_RAW"), function(menu)
	if menu.guild_id then
		request_raw("/guilds/" .. menu.guild_id, "GUILD")
	end
end, {
	icon = ICON,
	when = function(menu)
		return menu.guild_id ~= nil and menu.channel_id == nil
	end,
})

astral.ui.insert({ id = "Note^>" }, function(node)
	if not node.author_id then
		return nil
	end
	return {
		type = astral.InsertNodeType.View,
		action = "user_" .. node.author_id,
		row = true,
		margin = { 0, 8, 0, 16 },
		children = {
			{ type = astral.InsertNodeType.Image, icon = ICON, width = 16, height = 16, margin = { 0, 0, 8, 0 } },
			{ type = astral.InsertNodeType.Text, text = t("VIEW_RAW"), size = 16 },
		},
	}
end, function(_, action)
	local user = action:match("^user_(%d+)$")
	if user then
		request_raw("/users/" .. user .. "/profile", "USER")
	end
end)
