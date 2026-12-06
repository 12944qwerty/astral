local t = astral.i18n.t

astral.commands.register({
	name = "SLUG",
	description = t("DESCRIPTION"),
	options = {
		{ name = "text", description = t("TEXT"), type = astral.OptionType.String, required = true },
	},
	execute = function(args)
		return { send = { content = args.text:upper() } }
	end,
})
