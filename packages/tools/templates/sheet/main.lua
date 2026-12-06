local t = astral.i18n.t
local Item = astral.ui.build

local function render(state)
	return {
		title = t("TITLE"),
		items = {
			Item.text(t("COUNT"):format(state.count)),
			Item.buttons({
				{ label = t("ADD"), action = "add", style = astral.ButtonStyle.Primary },
				{ label = t("RESET"), action = "reset" },
			}),
		},
	}
end

local actions = {
	add = |state| -> { count = state.count + 1 },
	reset = || -> { count = 0 },
}

astral.settings.button("open", t("OPEN"), function()
	astral.ui.mount(render, { count = 0 }, actions)
end, { subtitle = t("OPEN_SUBTITLE") })
