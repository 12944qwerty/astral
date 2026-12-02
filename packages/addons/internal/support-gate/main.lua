local t = astral.i18n.t

local GUILD_ID = "1575508337838006282"
local CHAT_CHANNEL_ID = "1575508340916625595"
local SUPPORT_FORUM_ID = "1575508341092913212"

local READING_SECONDS = 10
local TICK_MS = 1000
local CLEANUP_DELAYS_MS = { 150, 1500, 5000 }

local CRITICAL = 0xFFF23F43
local CRITICAL_FILL = 0x1FF23F43
local BORDER_STRONG = 0xFF4E5058
local SURFACE_HIGH = 0xFF2B2D31
local WARNING = 0xFFF0B232
local HEADING_TEXT = 0xFFF2F3F5
local LINK = 0xFF00A8FC
local MUTED_ICON = 0xFFB5BAC1

local ANSWERS = { "chat", "forum", "dm" }
local ANSWER_LABELS = { chat = "ANSWER_CHAT", forum = "ANSWER_FORUM", dm = "ANSWER_DM" }

local gate
local seen_channel

local function hoisted_roles()
	local guild = astral.discord.guild(GUILD_ID)
	local hoisted = {}
	for id, role in pairs(guild and guild.roles or {}) do
		if role.hoist then
			hoisted[id] = true
		end
	end
	return next(hoisted) and hoisted or nil
end

local function is_gated()
	local me = astral.discord.me()
	local member = me and astral.discord.member(GUILD_ID, me)
	if not member then
		return false
	end
	local hoisted = hoisted_roles()
	if not hoisted then
		return false
	end
	for _, role in ipairs(member.roles or {}) do
		if hoisted[role] then
			return false
		end
	end
	return true
end

local function accepted()
	local me = astral.discord.me()
	return me ~= nil and astral.storage.get("accepted") == me
end

local function blocks(channel_id)
	return channel_id == CHAT_CHANNEL_ID and is_gated() and not accepted()
end

local function shuffled_answers()
	local answers = { table.unpack(ANSWERS) }
	for index = #answers, 2, -1 do
		local swap = math.random(index)
		answers[index], answers[swap] = answers[swap], answers[index]
	end
	return answers
end

local function open_forum()
	astral.ui.open_channel(SUPPORT_FORUM_ID)
end

local function accept_label(state)
	if state.left > 0 then
		return t("WAIT", { seconds = tostring(state.left) })
	end
	return state.picked == "forum" and t("ACCEPT") or t("ANSWER_FIRST")
end

local function notice()
	return {
		type = astral.SheetItemType.Column,
		background = CRITICAL_FILL,
		border = CRITICAL,
		border_width = 2,
		radius = 16,
		padding = 16,
		spacing = 12,
		items = {
			{
				type = astral.SheetItemType.Row,
				spacing = 10,
				items = {
					{ type = astral.SheetItemType.Icon, name = "warning", size = 28, color = CRITICAL },
					{ type = astral.SheetItemType.Text, text = t("HEADING"), bold = true, size = 17, color = CRITICAL },
				},
			},
			{ type = astral.SheetItemType.Text, text = t("BODY") },
			{
				type = astral.SheetItemType.Buttons,
				buttons = { { label = t("OPEN_FORUM"), action = "forum", style = astral.ButtonStyle.Danger } },
			},
		},
	}
end

local function answer_row(state, answer)
	local chosen = state.picked == answer
	local wrong = chosen and answer ~= "forum"
	return {
		type = astral.SheetItemType.Row,
		border = wrong and CRITICAL or BORDER_STRONG,
		background = wrong and CRITICAL_FILL or nil,
		radius = 12,
		padding = 12,
		action = "answer:" .. answer,
		items = {
			{ type = astral.SheetItemType.Text, text = (chosen and "● " or "○ ") .. t(ANSWER_LABELS[answer]) },
		},
	}
end

local function render(state)
	local items = { notice(), { type = astral.SheetItemType.Text, text = t("QUESTION"), bold = true } }
	for _, answer in ipairs(state.answers) do
		items[#items + 1] = answer_row(state, answer)
	end
	if state.picked and state.picked ~= "forum" then
		items[#items + 1] =
			{ type = astral.SheetItemType.Text, text = t("WRONG"), color = astral.SheetColor.Danger, size = 13 }
	end
	return {
		title = t("TITLE"),
		expanded = true,
		items = items,
		footer = {
			{
				type = astral.SheetItemType.Buttons,
				direction = astral.Direction.Column,
				buttons = {
					{
						label = accept_label(state),
						action = "accept",
						style = astral.ButtonStyle.Primary,
						disabled = not (state.picked == "forum" and state.left == 0),
					},
					{ label = t("LATER"), action = "later", style = astral.ButtonStyle.Secondary },
				},
			},
		},
	}
end

local function refresh_gate()
	if gate then
		gate.sheet:update(render(gate))
	end
end

local function tick(state)
	if gate ~= state or state.left == 0 then
		return
	end
	state.left = state.left - 1
	refresh_gate()
	astral.time.after(TICK_MS, function()
		tick(state)
	end)
end

local function restart_countdown(state)
	state.left = READING_SECONDS
	state.round = state.round + 1
	local round = state.round
	astral.time.after(TICK_MS, function()
		if state.round == round then
			tick(state)
		end
	end)
end

local function handle(state, action)
	if action == "closed" then
		gate = nil
		return
	end
	local answer = action:match("^answer:(%a+)$")
	if answer then
		state.picked = answer
		if answer ~= "forum" then
			restart_countdown(state)
		end
		refresh_gate()
	elseif action == "forum" then
		state.sheet:close()
		open_forum()
	elseif action == "accept" and state.picked == "forum" and state.left == 0 then
		astral.storage.set("accepted", astral.discord.me() or "")
		state.sheet:close()
	elseif action == "later" then
		state.sheet:close()
	end
end

local function open_gate()
	if gate then
		return
	end
	local state = { answers = shuffled_answers(), left = READING_SECONDS, round = 0 }
	gate = state
	state.sheet = astral.ui.sheet(render(state), function(action)
		handle(state, action)
	end)
	restart_countdown(state)
end

local function refuse()
	astral.ui.toast(t("BLOCKED"))
	open_gate()
end

local function utc_timestamp(ms)
	local seconds = ms // 1000
	local days, clock = seconds // 86400, seconds % 86400
	local shifted = days + 719468
	local era = shifted // 146097
	local day_of_era = shifted - era * 146097
	local year_of_era = (day_of_era - day_of_era // 1460 + day_of_era // 36524 - day_of_era // 146096) // 365
	local day_of_year = day_of_era - (365 * year_of_era + year_of_era // 4 - year_of_era // 100)
	local month_index = (5 * day_of_year + 2) // 153
	local day = day_of_year - (153 * month_index + 2) // 5 + 1
	local month = month_index < 10 and month_index + 3 or month_index - 9
	local year = year_of_era + era * 400 + (month <= 2 and 1 or 0)
	return string.format(
		"%04d-%02d-%02dT%02d:%02d:%02d.%03d+00:00",
		year,
		month,
		day,
		clock // 3600,
		clock % 3600 // 60,
		clock % 60,
		ms % 1000
	)
end

local function settled_message(message, channel_id)
	local me = astral.discord.me() or ""
	local user = astral.discord.user(me) or {}
	return {
		id = message.nonce,
		nonce = message.nonce,
		channel_id = channel_id,
		type = 0,
		content = type(message.content) == "string" and message.content or "",
		author = {
			id = me,
			username = user.username or "",
			global_name = user.global_name,
			avatar = user.avatar,
			discriminator = "0",
		},
		timestamp = utc_timestamp(astral.time.now_ms()),
		attachments = astral.json.array(),
		embeds = astral.json.array(),
		mentions = astral.json.array(),
		mention_roles = astral.json.array(),
		components = astral.json.array(),
		pinned = false,
		tts = false,
		flags = 0,
	}
end

local function remove_locally(id, channel_id)
	for _, delay in ipairs(CLEANUP_DELAYS_MS) do
		astral.time.after(delay, function()
			astral.gateway.dispatch("MESSAGE_DELETE", { id = id, channel_id = channel_id })
		end)
	end
end

astral.net.intercept({
	method = "POST",
	path = "^/api/v%d+/channels/%d+/messages$",
	request = function(request)
		local channel_id = request.path:match("/channels/(%d+)/messages")
		if not blocks(channel_id) then
			return nil
		end
		refuse()
		local ok, message = pcall(astral.json.decode, request.body or "")
		if not ok or type(message) ~= "table" or type(message.nonce) ~= "string" then
			return { status = 204 }
		end
		remove_locally(message.nonce, channel_id)
		return { status = 200, body = astral.json.encode(settled_message(message, channel_id)) }
	end,
})

astral.net.intercept({
	method = "POST",
	path = "^/api/v%d+/channels/%d+/attachments$",
	request = function(request)
		if not blocks(request.path:match("/channels/(%d+)/attachments")) then
			return nil
		end
		refuse()
		return { status = 403, body = astral.json.encode({ message = t("BLOCKED"), code = 50013 }) }
	end,
})

local function note_channel(channel_id)
	if channel_id == seen_channel then
		return
	end
	seen_channel = channel_id
	if blocks(channel_id) then
		astral.time.after(0, open_gate)
	end
end

local function shows_banner(channel_id)
	return channel_id == CHAT_CHANNEL_ID and not astral.storage.get("bannerDismissed") and is_gated()
end

local function banner()
	return {
		type = astral.InsertNodeType.View,
		background = BORDER_STRONG,
		radius = 18,
		padding = 1,
		margin = { 16, 0, 16, 8 },
		fill = true,
		position = astral.InsertPosition.Start,
		children = {
			{
				type = astral.InsertNodeType.View,
				row = true,
				fill = true,
				align = astral.Align.Center,
				background = SURFACE_HIGH,
				radius = 17,
				padding = 4,
				children = {
					{
						type = astral.InsertNodeType.View,
						row = true,
						fill = true,
						align = astral.Align.Center,
						padding = { 12, 8, 0, 8 },
						action = "forum",
						children = {
							{
								type = astral.InsertNodeType.Image,
								icon = "res://ic_mana_warning",
								color = WARNING,
								width = 20,
								height = 20,
								fixed = true,
								margin = { 0, 0, 12, 0 },
							},
							{
								type = astral.InsertNodeType.View,
								fill = true,
								children = {
									{
										type = astral.InsertNodeType.Text,
										text = t("BANNER"),
										size = 14,
										weight = 600,
										color = HEADING_TEXT,
									},
									{
										type = astral.InsertNodeType.Text,
										text = t("BANNER_ACTION"),
										size = 14,
										weight = 500,
										color = LINK,
										margin = { 0, 2, 0, 0 },
									},
								},
							},
						},
					},
					{
						type = astral.InsertNodeType.View,
						row = true,
						align = astral.Align.Center,
						justify = astral.Justify.Center,
						width = 32,
						height = 32,
						fixed = true,
						action = "dismiss",
						children = {
							{
								type = astral.InsertNodeType.Image,
								icon = "res://ic_mana_x_small",
								color = MUTED_ICON,
								width = 20,
								height = 20,
							},
						},
					},
				},
			},
		},
	}
end

astral.ui.insert({ id = "composer-floating" }, function(node)
	note_channel(node.channel_id)
	if not shows_banner(node.channel_id) then
		return nil
	end
	return banner()
end, function(_, action)
	if action == "forum" then
		open_forum()
	elseif action == "dismiss" then
		astral.storage.set("bannerDismissed", true)
		astral.ui.refresh()
	end
end)

astral.events.on(astral.Event.Gateway, function()
	astral.ui.refresh()
	return nil
end, { "READY", "GUILD_MEMBER_UPDATE" })
