local INPUT_ROW = "^^"
local COMPOSER_ROW = "^^^"

for _, path in ipairs({ INPUT_ROW, COMPOSER_ROW }) do
	astral.ui.patch({ id = "composer.attachments", path = path }, || -> { reverse = true })
end
