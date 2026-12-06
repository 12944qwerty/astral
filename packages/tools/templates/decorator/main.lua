local Pill, Shape = astral.Pill, astral.Shape
local settings = astral.settings.values
local t = astral.i18n.t

local general = astral.settings.section(t("GENERAL"))
general:switch("showPill", t("SHOW_PILL"), true, t("SHOW_PILL_SUBTITLE"))

astral.ui.decorate(astral.Target.MessageAuthor, function(node)
	if not settings.showPill or not node.user_id then
		return nil
	end
	return Pill(t("PILL")):color("#5865F2"):shaped(Shape.Pill)
end)
