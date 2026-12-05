---@meta discord

---@class discord.ActionRowComponent
---@field components (discord.ButtonComponent|discord.ChannelSelectComponent|discord.MentionableSelectComponent|discord.RoleSelectComponent|discord.StringSelectComponent|discord.TextInputComponent|discord.UserSelectComponent)[]
---@field id integer
---@field type integer

---@class discord.ActionRowComponentForMessageRequest
---@field components (discord.ButtonComponentForMessageRequest|discord.ChannelSelectComponentForMessageRequest|discord.MentionableSelectComponentForMessageRequest|discord.RoleSelectComponentForMessageRequest|discord.StringSelectComponentForMessageRequest|discord.UserSelectComponentForMessageRequest)[]
---@field id? integer
---@field type integer

---@alias discord.ActivityActionTypes
---| 1 # JOIN
---| 2 # SPECTATE
---| 3 # LISTEN
---| 5 # JOIN_REQUEST
---| 6 # STREAM_REQUEST

---@alias discord.AfkTimeouts
---| 60 # ONE_MINUTE
---| 300 # FIVE_MINUTES
---| 900 # FIFTEEN_MINUTES
---| 1800 # THIRTY_MINUTES
---| 3600 # ONE_HOUR

---@alias discord.AllowedMentionTypes
---| "users" # USERS
---| "roles" # ROLES
---| "everyone" # EVERYONE

---@class discord.Application
---@field bot? discord.User
---@field bot_public? boolean
---@field bot_require_code_grant? boolean
---@field conjure_project_id? discord.SnowflakeType
---@field cover_image? string
---@field custom_install_url? string
---@field description string
---@field flags integer
---@field flags_new string
---@field guild_id? discord.SnowflakeType
---@field icon? string
---@field id discord.SnowflakeType
---@field install_params? discord.ApplicationOAuth2InstallParamsResponse
---@field integration_types_config? table<string, discord.ApplicationIntegrationTypeConfigurationResponse>
---@field max_participants? integer
---@field name string
---@field primary_sku_id? discord.SnowflakeType
---@field privacy_policy_url? string
---@field rpc_origins? string[]
---@field slug? string
---@field tags? string[]
---@field terms_of_service_url? string
---@field type? discord.ApplicationTypes
---@field verify_key string
---@field vibegrations_project_id? discord.SnowflakeType

---@class discord.ApplicationCommandInteractionMetadata
---@field authorizing_integration_owners table<string, discord.SnowflakeType>
---@field id discord.SnowflakeType
---@field original_response_message_id? discord.SnowflakeType
---@field target_message_id? discord.SnowflakeType
---@field target_user? discord.User
---@field type integer
---@field user? discord.User

---@class discord.ApplicationIntegrationTypeConfigurationResponse
---@field oauth2_install_params? discord.ApplicationOAuth2InstallParamsResponse

---@class discord.ApplicationOAuth2InstallParamsResponse
---@field permissions string
---@field scopes string[]

---@alias discord.ApplicationTypes
---| 4 # GUILD_ROLE_SUBSCRIPTIONS

---@alias discord.AvailableLocalesEnum
---| "ar" # ar
---| "bg" # bg
---| "cs" # cs
---| "da" # da
---| "de" # de
---| "el" # el
---| "en-GB" # en-GB
---| "en-US" # en-US
---| "es-419" # es-419
---| "es-ES" # es-ES
---| "fi" # fi
---| "fr" # fr
---| "he" # he
---| "hi" # hi
---| "hr" # hr
---| "hu" # hu
---| "id" # id
---| "it" # it
---| "ja" # ja
---| "ko" # ko
---| "lt" # lt
---| "nl" # nl
---| "no" # no
---| "pl" # pl
---| "pt-BR" # pt-BR
---| "ro" # ro
---| "ru" # ru
---| "sv-SE" # sv-SE
---| "th" # th
---| "tr" # tr
---| "uk" # uk
---| "vi" # vi
---| "zh-CN" # zh-CN
---| "zh-TW" # zh-TW

---@class discord.BasicApplicationResponseWithBot
---@field bot? discord.User
---@field cover_image? string
---@field description string
---@field flags integer
---@field flags_new string
---@field icon? string
---@field id discord.SnowflakeType
---@field name string
---@field primary_sku_id? discord.SnowflakeType
---@field type? discord.ApplicationTypes

---@class discord.BasicGuildMember
---@field avatar? string the member's guild avatar hash
---@field avatar_decoration_data? discord.UserAvatarDecoration data for the member's guild avatar decoration
---@field banner? string the member's guild banner hash
---@field collectibles? discord.UserCollectibles data for the member's collectibles
---@field communication_disabled_until? string when the user's timeout will expire and the user will be able to communicate in the guild again, null or a time in the past if the user is not timed out
---@field flags integer guild member flags represented as a bit set, defaults to 0
---@field joined_at string when the user joined the guild
---@field nick? string this user's guild nickname
---@field pending boolean whether the user has not yet passed the guild's Membership Screening requirements
---@field premium_since? string when the user started boosting the guild
---@field roles discord.SnowflakeType[] array of role object ids

---@class discord.BasicMessage
---@field activity? discord.MessageActivity
---@field actor? discord.User
---@field application? discord.BasicApplicationResponseWithBot
---@field application_id? discord.SnowflakeType
---@field attachments discord.MessageAttachment[]
---@field author discord.User
---@field call? discord.MessageCall
---@field channel_id discord.SnowflakeType
---@field components (discord.ActionRowComponent|discord.ContainerComponent|discord.FileComponent|discord.MediaGalleryComponent|discord.SectionComponent|discord.SeparatorComponent|discord.TextDisplayComponent)[]
---@field content string
---@field edited_timestamp? string
---@field embeds discord.MessageEmbed[]
---@field flags integer
---@field id discord.SnowflakeType
---@field interaction? discord.MessageInteraction
---@field interaction_metadata? discord.ApplicationCommandInteractionMetadata|discord.MessageComponentInteractionMetadata|discord.ModalSubmitInteractionMetadata
---@field lobby_member? discord.MessageLobbyMember
---@field mention_channels? discord.MessageMentionChannel[]
---@field mention_everyone boolean
---@field mention_roles discord.SnowflakeType[]
---@field mentions discord.User[]
---@field message_reference? discord.MessageReference
---@field message_snapshots? discord.MessageSnapshot[]
---@field nonce? integer|string
---@field pinned boolean
---@field poll? discord.Poll
---@field position? integer
---@field purchase_notification? discord.PurchaseNotification
---@field resolved? discord.ResolvedObjects
---@field role_subscription_data? discord.MessageRoleSubscriptionData
---@field shared_client_theme? discord.CustomClientTheme
---@field sticker_items? discord.MessageStickerItem[]
---@field stickers? (discord.GuildSticker|discord.StandardSticker)[]
---@field thread? discord.Thread
---@field timestamp string
---@field tts boolean
---@field type discord.MessageType
---@field webhook_id? discord.SnowflakeType

---@class discord.ButtonComponent
---@field custom_id? string
---@field disabled? boolean
---@field emoji? discord.ComponentEmoji
---@field id integer
---@field label? string
---@field sku_id? discord.SnowflakeType
---@field style discord.ButtonStyleTypes
---@field type integer
---@field url? string

---@class discord.ButtonComponentForMessageRequest
---@field custom_id? string
---@field disabled? boolean
---@field emoji? discord.ComponentEmojiForRequest
---@field id? integer
---@field label? string
---@field sku_id? discord.SnowflakeType
---@field style discord.ButtonStyleTypes
---@field type integer
---@field url? string

---@alias discord.ButtonStyleTypes
---| 1 # PRIMARY
---| 2 # SECONDARY
---| 3 # SUCCESS
---| 4 # DANGER
---| 5 # LINK
---| 6 # PREMIUM

---@class discord.ChannelPermissionOverwrite
---@field allow string
---@field deny string
---@field id discord.SnowflakeType
---@field type discord.ChannelPermissionOverwrites

---@alias discord.ChannelPermissionOverwrites
---| 0 # ROLE
---| 1 # MEMBER

---@class discord.ChannelSelectComponent
---@field channel_types? discord.ChannelTypes[]
---@field custom_id string
---@field default_values? discord.ChannelSelectDefaultValueResponse[]
---@field disabled? boolean
---@field id integer
---@field max_values integer
---@field min_values integer
---@field placeholder? string
---@field type integer

---@class discord.ChannelSelectComponentForMessageRequest
---@field channel_types? discord.ChannelTypes[]
---@field custom_id string
---@field default_values? discord.ChannelSelectDefaultValue[]
---@field disabled? boolean
---@field id? integer
---@field max_values? integer
---@field min_values? integer
---@field placeholder? string
---@field required? boolean
---@field type integer

---@class discord.ChannelSelectDefaultValue
---@field id discord.SnowflakeType
---@field type string

---@class discord.ChannelSelectDefaultValueResponse
---@field id discord.SnowflakeType
---@field type string

---@alias discord.ChannelTypes
---| 1 # DM
---| 3 # GROUP_DM
---| 0 # GUILD_TEXT
---| 2 # GUILD_VOICE
---| 4 # GUILD_CATEGORY
---| 5 # GUILD_ANNOUNCEMENT
---| 10 # ANNOUNCEMENT_THREAD
---| 11 # PUBLIC_THREAD
---| 12 # PRIVATE_THREAD
---| 13 # GUILD_STAGE_VOICE
---| 14 # GUILD_DIRECTORY
---| 15 # GUILD_FORUM

---@class discord.ComponentEmoji
---@field animated? boolean
---@field id? discord.SnowflakeType
---@field name string

---@class discord.ComponentEmojiForRequest
---@field id? discord.SnowflakeType
---@field name string

---@class discord.ContainerComponent
---@field accent_color? integer
---@field components (discord.ActionRowComponent|discord.FileComponent|discord.MediaGalleryComponent|discord.SectionComponent|discord.SeparatorComponent|discord.TextDisplayComponent)[]
---@field id integer
---@field spoiler boolean
---@field type integer

---@class discord.ContainerComponentForMessageRequest
---@field accent_color? integer
---@field components (discord.ActionRowComponentForMessageRequest|discord.FileComponentForMessageRequest|discord.MediaGalleryComponentForMessageRequest|discord.SectionComponentForMessageRequest|discord.SeparatorComponentForMessageRequest|discord.TextDisplayComponentForMessageRequest)[]
---@field id? integer
---@field spoiler? boolean
---@field type integer

---@class discord.ContentScanMetadata
---@field flags integer

---@class discord.CustomClientTheme
---@field base_mix integer
---@field base_theme discord.MessageShareCustomUserThemeBaseTheme
---@field colors string[]
---@field gradient_angle integer

---@class discord.DefaultReactionEmoji
---@field emoji_id? discord.SnowflakeType
---@field emoji_name? string

---@class discord.Emoji
---@field animated boolean
---@field available boolean
---@field id discord.SnowflakeType
---@field managed boolean
---@field name string
---@field require_colons boolean
---@field roles discord.SnowflakeType[]
---@field user? discord.User

---@class discord.FileComponent
---@field file discord.UnfurledMedia
---@field id integer
---@field name? string
---@field size? integer
---@field spoiler boolean
---@field type integer

---@class discord.FileComponentForMessageRequest
---@field file discord.UnfurledMediaRequestWithAttachmentReferenceRequired
---@field id? integer
---@field spoiler? boolean
---@field type integer

---@alias discord.ForumLayout
---| 0 # DEFAULT
---| 1 # LIST
---| 2 # GRID

---@class discord.ForumTag
---@field emoji_id? discord.SnowflakeType
---@field emoji_name? string
---@field id discord.SnowflakeType
---@field moderated boolean
---@field name string

---@class discord.Guild
---@field afk_channel_id? discord.SnowflakeType
---@field afk_timeout discord.AfkTimeouts
---@field application_id? discord.SnowflakeType
---@field banner? string
---@field default_message_notifications discord.UserNotificationSettings
---@field description? string
---@field discovery_splash? string
---@field emojis discord.Emoji[]
---@field explicit_content_filter discord.GuildExplicitContentFilterTypes
---@field features discord.GuildFeatures[]
---@field home_header? string
---@field icon? string
---@field id discord.SnowflakeType
---@field incidents_data? discord.GuildIncidentsData
---@field max_members integer
---@field max_presences? integer
---@field max_stage_video_channel_users integer
---@field max_video_channel_users integer
---@field mfa_level discord.GuildMFALevel
---@field name string
---@field nsfw boolean
---@field nsfw_level discord.GuildNSFWContentLevel
---@field owner_id discord.SnowflakeType
---@field preferred_locale discord.AvailableLocalesEnum
---@field premium_progress_bar_enabled boolean
---@field premium_progress_bar_enabled_user_updated_at? string
---@field premium_subscription_count integer
---@field premium_tier discord.PremiumGuildTiers
---@field public_updates_channel_id? discord.SnowflakeType
---@field region string
---@field roles discord.GuildRole[]
---@field rules_channel_id? discord.SnowflakeType
---@field safety_alerts_channel_id? discord.SnowflakeType
---@field splash? string
---@field stickers discord.GuildSticker[]
---@field system_channel_flags integer
---@field system_channel_id? discord.SnowflakeType
---@field vanity_url_code? string
---@field verification_level discord.VerificationLevels
---@field widget_channel_id? discord.SnowflakeType
---@field widget_enabled boolean

---@class discord.GuildChannel
---@field available_tags? discord.ForumTag[]
---@field bitrate? integer
---@field default_auto_archive_duration? discord.ThreadAutoArchiveDuration
---@field default_forum_layout? discord.ForumLayout
---@field default_reaction_emoji? discord.DefaultReactionEmoji
---@field default_sort_order? discord.ThreadSortOrder
---@field default_tag_setting? discord.ThreadSearchTagSetting
---@field default_thread_rate_limit_per_user? integer
---@field flags integer
---@field guild_id discord.SnowflakeType
---@field id discord.SnowflakeType
---@field last_message_id? discord.SnowflakeType
---@field last_pin_timestamp? string
---@field name string
---@field nsfw? boolean
---@field parent_id? discord.SnowflakeType
---@field permission_overwrites? discord.ChannelPermissionOverwrite[]
---@field permissions? string
---@field position integer
---@field rate_limit_per_user? integer
---@field rtc_region? string
---@field topic? string
---@field type integer
---@field user_limit? integer
---@field video_quality_mode? discord.VideoQualityModes

---@alias discord.GuildExplicitContentFilterTypes
---| 0 # DISABLED
---| 1 # MEMBERS_WITHOUT_ROLES
---| 2 # ALL_MEMBERS

---@alias discord.GuildFeatures
---| "ANIMATED_BANNER" # ANIMATED_BANNER
---| "ANIMATED_ICON" # ANIMATED_ICON
---| "APPLICATION_COMMAND_PERMISSIONS_V2" # APPLICATION_COMMAND_PERMISSIONS_V2
---| "AUTO_MODERATION" # AUTO_MODERATION
---| "BANNER" # BANNER
---| "COMMUNITY" # COMMUNITY
---| "CREATOR_MONETIZABLE_PROVISIONAL" # CREATOR_MONETIZABLE_PROVISIONAL
---| "CREATOR_STORE_PAGE" # CREATOR_STORE_PAGE
---| "DEVELOPER_SUPPORT_SERVER" # DEVELOPER_SUPPORT_SERVER
---| "DISCOVERABLE" # DISCOVERABLE
---| "FEATURABLE" # FEATURABLE
---| "INVITES_DISABLED" # INVITES_DISABLED
---| "INVITE_SPLASH" # INVITE_SPLASH
---| "MEMBER_VERIFICATION_GATE_ENABLED" # MEMBER_VERIFICATION_GATE_ENABLED
---| "MORE_STICKERS" # MORE_STICKERS
---| "NEWS" # NEWS
---| "PARTNERED" # PARTNERED
---| "PREVIEW_ENABLED" # PREVIEW_ENABLED
---| "RAID_ALERTS_DISABLED" # RAID_ALERTS_DISABLED
---| "PRUNE_REQUIRES_ADMIN" # PRUNE_REQUIRES_ADMIN
---| "ROLE_ICONS" # ROLE_ICONS
---| "ROLE_SUBSCRIPTIONS_AVAILABLE_FOR_PURCHASE" # ROLE_SUBSCRIPTIONS_AVAILABLE_FOR_PURCHASE
---| "ROLE_SUBSCRIPTIONS_ENABLED" # ROLE_SUBSCRIPTIONS_ENABLED
---| "TICKETED_EVENTS_ENABLED" # TICKETED_EVENTS_ENABLED
---| "VANITY_URL" # VANITY_URL
---| "VERIFIED" # VERIFIED
---| "VIP_REGIONS" # VIP_REGIONS
---| "WELCOME_SCREEN_ENABLED" # WELCOME_SCREEN_ENABLED
---| "OFFICIAL_GAME_GUILD" # OFFICIAL_GAME_GUILD

---@class discord.GuildIncidentsData
---@field dms_disabled_until? string When direct messages get enabled again
---@field invites_disabled_until? string When invites get enabled again

---@alias discord.GuildMFALevel
---| 0 # NONE
---| 1 # ELEVATED

---@class discord.GuildMember
---@field avatar? string the member's guild avatar hash
---@field avatar_decoration_data? discord.UserAvatarDecoration data for the member's guild avatar decoration
---@field banner? string the member's guild banner hash
---@field collectibles? discord.UserCollectibles data for the member's collectibles
---@field communication_disabled_until? string when the user's timeout will expire and the user will be able to communicate in the guild again, null or a time in the past if the user is not timed out
---@field deaf boolean whether the user is deafened in voice channels
---@field flags integer guild member flags represented as a bit set, defaults to 0
---@field joined_at string when the user joined the guild
---@field mute boolean whether the user is muted in voice channels
---@field nick? string this user's guild nickname
---@field pending boolean whether the user has not yet passed the guild's Membership Screening requirements
---@field premium_since? string when the user started boosting the guild
---@field roles discord.SnowflakeType[] array of role object ids
---@field user discord.User the user this guild member represents

---@alias discord.GuildNSFWContentLevel
---| 0 # DEFAULT
---| 1 # EXPLICIT
---| 2 # SAFE
---| 3 # AGE_RESTRICTED

---@class discord.GuildProductPurchase
---@field listing_id discord.SnowflakeType
---@field product_name string

---@class discord.GuildRole
---@field color integer
---@field colors discord.GuildRoleColors
---@field flags integer
---@field hoist boolean
---@field icon? string
---@field id discord.SnowflakeType
---@field managed boolean
---@field mentionable boolean
---@field name string
---@field permissions string
---@field position integer
---@field tags? discord.GuildRoleTags
---@field unicode_emoji? string

---@class discord.GuildRoleColors
---@field primary_color integer
---@field secondary_color? integer
---@field tertiary_color? integer

---@class discord.GuildRoleTags
---@field available_for_purchase? any
---@field bot_id? discord.SnowflakeType
---@field guild_connections? any
---@field integration_id? discord.SnowflakeType
---@field premium_subscriber? any
---@field subscription_listing_id? discord.SnowflakeType

---@class discord.GuildSticker
---@field available boolean
---@field description? string
---@field format_type? discord.StickerFormatTypes
---@field guild_id discord.SnowflakeType
---@field id discord.SnowflakeType
---@field name string
---@field tags string
---@field type integer
---@field user? discord.User

---@alias discord.Int53Type integer

---@alias discord.InteractionTypes
---| 1 # PING
---| 2 # APPLICATION_COMMAND
---| 3 # MESSAGE_COMPONENT
---| 4 # APPLICATION_COMMAND_AUTOCOMPLETE
---| 5 # MODAL_SUBMIT
---| 6 # SOCIAL_LAYER_SKU_PURCHASE_ELIGIBILITY

---@class discord.MediaGalleryComponent
---@field id integer
---@field items discord.MediaGalleryItem[]
---@field type integer

---@class discord.MediaGalleryComponentForMessageRequest
---@field id? integer
---@field items discord.MediaGalleryItemForMessageRequest[]
---@field type integer

---@class discord.MediaGalleryItem
---@field description? string
---@field media discord.UnfurledMedia
---@field spoiler boolean

---@class discord.MediaGalleryItemForMessageRequest
---@field description? string
---@field media discord.UnfurledMediaRequest
---@field spoiler? boolean

---@class discord.MentionableSelectComponent
---@field custom_id string
---@field default_values? (discord.RoleSelectDefaultValueResponse|discord.UserSelectDefaultValueResponse)[]
---@field disabled? boolean
---@field id integer
---@field max_values integer
---@field min_values integer
---@field placeholder? string
---@field type integer

---@class discord.MentionableSelectComponentForMessageRequest
---@field custom_id string
---@field default_values? (discord.RoleSelectDefaultValue|discord.UserSelectDefaultValue)[]
---@field disabled? boolean
---@field id? integer
---@field max_values? integer
---@field min_values? integer
---@field placeholder? string
---@field required? boolean
---@field type integer

---@class discord.Message
---@field activity? discord.MessageActivity
---@field actor? discord.User
---@field application? discord.BasicApplicationResponseWithBot
---@field application_id? discord.SnowflakeType
---@field attachments discord.MessageAttachment[]
---@field author discord.User
---@field call? discord.MessageCall
---@field channel_id discord.SnowflakeType
---@field components (discord.ActionRowComponent|discord.ContainerComponent|discord.FileComponent|discord.MediaGalleryComponent|discord.SectionComponent|discord.SeparatorComponent|discord.TextDisplayComponent)[]
---@field content string
---@field edited_timestamp? string
---@field embeds discord.MessageEmbed[]
---@field flags integer
---@field id discord.SnowflakeType
---@field interaction? discord.MessageInteraction
---@field interaction_metadata? discord.ApplicationCommandInteractionMetadata|discord.MessageComponentInteractionMetadata|discord.ModalSubmitInteractionMetadata
---@field lobby_member? discord.MessageLobbyMember
---@field mention_channels? discord.MessageMentionChannel[]
---@field mention_everyone boolean
---@field mention_roles discord.SnowflakeType[]
---@field mentions discord.User[]
---@field message_reference? discord.MessageReference
---@field message_snapshots? discord.MessageSnapshot[]
---@field nonce? integer|string
---@field pinned boolean
---@field poll? discord.Poll
---@field position? integer
---@field purchase_notification? discord.PurchaseNotification
---@field reactions? discord.MessageReaction[]
---@field referenced_message? discord.BasicMessage
---@field resolved? discord.ResolvedObjects
---@field role_subscription_data? discord.MessageRoleSubscriptionData
---@field shared_client_theme? discord.CustomClientTheme
---@field sticker_items? discord.MessageStickerItem[]
---@field stickers? (discord.GuildSticker|discord.StandardSticker)[]
---@field thread? discord.Thread
---@field timestamp string
---@field tts boolean
---@field type discord.MessageType
---@field webhook_id? discord.SnowflakeType

---@class discord.MessageActivity
---@field party_id? string
---@field type discord.ActivityActionTypes

---@class discord.MessageAllowedMentionsRequest
---@field parse? discord.AllowedMentionTypes[]
---@field replied_user? boolean
---@field roles? discord.SnowflakeType[]
---@field users? discord.SnowflakeType[]

---@class discord.MessageAttachment
---@field application? discord.Application
---@field clip_created_at? string
---@field clip_participants? discord.User[]
---@field content_type? string
---@field description? string
---@field duration_secs? number
---@field ephemeral? boolean
---@field filename string
---@field flags? integer
---@field height? integer
---@field id discord.SnowflakeType
---@field placeholder? string
---@field placeholder_version? integer
---@field proxy_url string
---@field size integer
---@field title? string
---@field url string
---@field waveform? string
---@field width? integer

---@class discord.MessageAttachmentRequest
---@field description? string
---@field duration_secs? number
---@field filename? string
---@field id discord.SnowflakeType
---@field is_spoiler? boolean
---@field title? string
---@field waveform? string

---@class discord.MessageCall
---@field ended_timestamp? string
---@field participants discord.SnowflakeType[]

---@class discord.MessageComponentInteractionMetadata
---@field authorizing_integration_owners table<string, discord.SnowflakeType>
---@field id discord.SnowflakeType
---@field interacted_message_id discord.SnowflakeType
---@field original_response_message_id? discord.SnowflakeType
---@field type integer
---@field user? discord.User

---@alias discord.MessageComponentSeparatorSpacingSize
---| 1 # SMALL
---| 2 # LARGE

---@alias discord.MessageComponentTypes
---| 1 # ACTION_ROW
---| 2 # BUTTON
---| 3 # STRING_SELECT
---| 4 # TEXT_INPUT
---| 5 # USER_SELECT
---| 6 # ROLE_SELECT
---| 7 # MENTIONABLE_SELECT
---| 8 # CHANNEL_SELECT
---| 9 # SECTION
---| 10 # TEXT_DISPLAY
---| 11 # THUMBNAIL
---| 12 # MEDIA_GALLERY
---| 13 # FILE
---| 14 # SEPARATOR
---| 17 # CONTAINER
---| 18 # LABEL
---| 19 # FILE_UPLOAD
---| 21 # RADIO_GROUP
---| 22 # CHECKBOX_GROUP
---| 23 # CHECKBOX

---@class discord.MessageEditRequestPartial
---@field allowed_mentions? discord.MessageAllowedMentionsRequest
---@field attachments? discord.MessageAttachmentRequest[]
---@field components? (discord.ActionRowComponentForMessageRequest|discord.ContainerComponentForMessageRequest|discord.FileComponentForMessageRequest|discord.MediaGalleryComponentForMessageRequest|discord.SectionComponentForMessageRequest|discord.SeparatorComponentForMessageRequest|discord.TextDisplayComponentForMessageRequest)[]
---@field content? string
---@field embeds? discord.RichEmbed[]
---@field flags? integer
---@field sticker_ids? discord.SnowflakeType[]

---@class discord.MessageEmbed
---@field audio? discord.MessageEmbedAudio
---@field author? discord.MessageEmbedAuthor
---@field color? integer
---@field components? discord.ContainerComponent[]
---@field description? string
---@field fields? discord.MessageEmbedField[]
---@field flags? integer
---@field footer? discord.MessageEmbedFooter
---@field image? discord.MessageEmbedImage
---@field provider? discord.MessageEmbedProvider
---@field thumbnail? discord.MessageEmbedImage
---@field timestamp? string
---@field title? string
---@field type string
---@field url? string
---@field video? discord.MessageEmbedVideo

---@class discord.MessageEmbedAudio
---@field content_type? string
---@field description? string
---@field proxy_url? string
---@field url? string

---@class discord.MessageEmbedAuthor
---@field icon_url? string
---@field name string
---@field proxy_icon_url? string
---@field url? string

---@class discord.MessageEmbedField
---@field inline boolean
---@field name string
---@field value string

---@class discord.MessageEmbedFooter
---@field icon_url? string
---@field proxy_icon_url? string
---@field text string

---@class discord.MessageEmbedImage
---@field content_type? string
---@field description? string
---@field flags? discord.UInt32Type
---@field height? discord.UInt32Type
---@field placeholder? string
---@field placeholder_version? discord.UInt32Type
---@field proxy_url? string
---@field url? string
---@field width? discord.UInt32Type

---@class discord.MessageEmbedProvider
---@field name string
---@field url? string

---@class discord.MessageEmbedVideo
---@field content_type? string
---@field description? string
---@field flags? discord.UInt32Type
---@field height? discord.UInt32Type
---@field placeholder? string
---@field placeholder_version? discord.UInt32Type
---@field proxy_url? string
---@field url? string
---@field width? discord.UInt32Type

---@class discord.MessageInteraction
---@field id discord.SnowflakeType
---@field name string
---@field name_localized? string
---@field type discord.InteractionTypes
---@field user? discord.User

---@class discord.MessageLobbyMember
---@field additional_name string

---@class discord.MessageMentionChannel
---@field guild_id discord.SnowflakeType
---@field id discord.SnowflakeType
---@field name string
---@field type discord.ChannelTypes

---@class discord.MessageReaction
---@field burst_colors string[]
---@field count integer
---@field count_details discord.MessageReactionCountDetails
---@field emoji discord.MessageReactionEmoji
---@field me boolean
---@field me_burst boolean

---@class discord.MessageReactionCountDetails
---@field burst integer
---@field normal integer

---@class discord.MessageReactionEmoji
---@field animated? boolean
---@field id? discord.SnowflakeType
---@field name? string

---@class discord.MessageReference
---@field channel_id discord.SnowflakeType
---@field guild_id? discord.SnowflakeType
---@field message_id? discord.SnowflakeType
---@field type discord.MessageReferenceType

---@alias discord.MessageReferenceType
---| 0 # DEFAULT

---@class discord.MessageRoleSubscriptionData
---@field is_renewal boolean
---@field role_subscription_listing_id discord.SnowflakeType
---@field tier_name string
---@field total_months_subscribed integer

---@alias discord.MessageShareCustomUserThemeBaseTheme
---| 0 # UNSET
---| 1 # DARK
---| 2 # LIGHT
---| 3 # DARKER
---| 4 # MIDNIGHT

---@class discord.MessageSnapshot
---@field message discord.MinimalContentMessage

---@class discord.MessageStickerItem
---@field format_type discord.StickerFormatTypes
---@field id discord.SnowflakeType
---@field name string

---@alias discord.MessageType
---| 0 # DEFAULT
---| 1 # RECIPIENT_ADD
---| 2 # RECIPIENT_REMOVE
---| 3 # CALL
---| 4 # CHANNEL_NAME_CHANGE
---| 5 # CHANNEL_ICON_CHANGE
---| 6 # CHANNEL_PINNED_MESSAGE
---| 7 # USER_JOIN
---| 8 # GUILD_BOOST
---| 9 # GUILD_BOOST_TIER_1
---| 10 # GUILD_BOOST_TIER_2
---| 11 # GUILD_BOOST_TIER_3
---| 12 # CHANNEL_FOLLOW_ADD
---| 14 # GUILD_DISCOVERY_DISQUALIFIED
---| 15 # GUILD_DISCOVERY_REQUALIFIED
---| 16 # GUILD_DISCOVERY_GRACE_PERIOD_INITIAL_WARNING
---| 17 # GUILD_DISCOVERY_GRACE_PERIOD_FINAL_WARNING
---| 18 # THREAD_CREATED
---| 19 # REPLY
---| 20 # CHAT_INPUT_COMMAND
---| 21 # THREAD_STARTER_MESSAGE
---| 22 # GUILD_INVITE_REMINDER
---| 23 # CONTEXT_MENU_COMMAND
---| 24 # AUTO_MODERATION_ACTION
---| 25 # ROLE_SUBSCRIPTION_PURCHASE
---| 26 # INTERACTION_PREMIUM_UPSELL
---| 27 # STAGE_START
---| 28 # STAGE_END
---| 29 # STAGE_SPEAKER
---| 31 # STAGE_TOPIC
---| 32 # GUILD_APPLICATION_PREMIUM_SUBSCRIPTION
---| 36 # GUILD_INCIDENT_ALERT_MODE_ENABLED
---| 37 # GUILD_INCIDENT_ALERT_MODE_DISABLED
---| 38 # GUILD_INCIDENT_REPORT_RAID
---| 39 # GUILD_INCIDENT_REPORT_FALSE_ALARM
---| 46 # POLL_RESULT
---| 55 # HD_STREAMING_UPGRADED

---@class discord.MinimalContentMessage
---@field attachments discord.MessageAttachment[]
---@field components (discord.ActionRowComponent|discord.ContainerComponent|discord.FileComponent|discord.MediaGalleryComponent|discord.SectionComponent|discord.SeparatorComponent|discord.TextDisplayComponent)[]
---@field content string
---@field edited_timestamp? string
---@field embeds discord.MessageEmbed[]
---@field flags integer
---@field mention_roles discord.SnowflakeType[]
---@field mentions discord.User[]
---@field sticker_items? discord.MessageStickerItem[]
---@field stickers? (discord.GuildSticker|discord.StandardSticker)[]
---@field timestamp string
---@field type discord.MessageType

---@class discord.ModalSubmitInteractionMetadata
---@field authorizing_integration_owners table<string, discord.SnowflakeType>
---@field id discord.SnowflakeType
---@field original_response_message_id? discord.SnowflakeType
---@field triggering_interaction_metadata discord.ApplicationCommandInteractionMetadata|discord.MessageComponentInteractionMetadata
---@field type integer
---@field user? discord.User

---@alias discord.NameplatePalette
---| "crimson" # CRIMSON
---| "berry" # BERRY
---| "sky" # SKY
---| "teal" # TEAL
---| "forest" # FOREST
---| "bubble_gum" # BUBBLE_GUM
---| "violet" # VIOLET
---| "cobalt" # COBALT
---| "clover" # CLOVER
---| "lemon" # LEMON
---| "white" # WHITE
---| "black" # BLACK

---@alias discord.OAuth2Scopes
---| "identify" # IDENTIFY
---| "email" # EMAIL
---| "connections" # CONNECTIONS
---| "guilds" # GUILDS
---| "guilds.join" # GUILDS_JOIN
---| "guilds.members.read" # GUILDS_MEMBERS_READ
---| "gdm.join" # GDM_JOIN
---| "bot" # BOT
---| "rpc" # RPC
---| "rpc.notifications.read" # RPC_NOTIFICATIONS_READ
---| "rpc.voice.read" # RPC_VOICE_READ
---| "rpc.voice.write" # RPC_VOICE_WRITE
---| "rpc.video.read" # RPC_VIDEO_READ
---| "rpc.video.write" # RPC_VIDEO_WRITE
---| "rpc.screenshare.read" # RPC_SCREENSHARE_READ
---| "rpc.screenshare.write" # RPC_SCREENSHARE_WRITE
---| "rpc.activities.write" # RPC_ACTIVITIES_WRITE
---| "webhook.incoming" # WEBHOOK_INCOMING
---| "messages.read" # MESSAGES_READ
---| "applications.builds.upload" # APPLICATIONS_BUILDS_UPLOAD
---| "applications.builds.read" # APPLICATIONS_BUILDS_READ
---| "applications.commands" # APPLICATIONS_COMMANDS
---| "applications.commands.permissions.update" # APPLICATIONS_COMMANDS_PERMISSIONS_UPDATE
---| "applications.commands.update" # APPLICATIONS_COMMANDS_UPDATE
---| "applications.store.update" # APPLICATIONS_STORE_UPDATE
---| "applications.entitlements" # APPLICATIONS_ENTITLEMENTS
---| "activities.read" # ACTIVITIES_READ
---| "activities.write" # ACTIVITIES_WRITE
---| "activities.invites.write" # ACTIVITIES_INVITES_WRITE
---| "relationships.read" # RELATIONSHIPS_READ
---| "voice" # VOICE
---| "dm_channels.read" # DM_CHANNELS_READ
---| "role_connections.write" # ROLE_CONNECTIONS_WRITE
---| "openid" # OPENID

---@class discord.Poll
---@field allow_multiselect boolean Whether a user can select multiple answers
---@field answers discord.PollAnswer[] Each of the answers available in the poll
---@field expiry string The time when the poll ends
---@field layout_type discord.PollLayoutTypes The layout type of the poll
---@field question discord.PollMediaResponse The question of the poll. Only `text` is supported.
---@field results discord.PollResults The results of the poll

---@class discord.PollAnswer
---@field answer_id integer The ID of the answer
---@field poll_media discord.PollMediaResponse The data of the answer

---@class discord.PollAnswerCreateRequest
---@field poll_media discord.PollMediaCreateRequest The data of the answer

---@class discord.PollAnswerDetails
---@field users discord.User[]

---@class discord.PollCreateRequest
---@field allow_multiselect? boolean Whether a user can select multiple answers
---@field answers discord.PollAnswerCreateRequest[] Each of the answers available in the poll, up to 10
---@field duration? integer Number of hours the poll should be open for, up to 32 days. Defaults to 24
---@field layout_type? discord.PollLayoutTypes The layout type of the poll. Defaults to... DEFAULT!
---@field question discord.PollMedia The question of the poll. Only `text` is supported.

---@class discord.PollEmoji
---@field animated? boolean Whether the emoji is animated
---@field id? discord.SnowflakeType The ID of the custom emoji
---@field name? string The name of the emoji, or the unicode emoji character

---@class discord.PollEmojiCreateRequest
---@field animated? boolean Whether the emoji is animated
---@field id? discord.SnowflakeType The ID of the custom emoji
---@field name? string The name of the emoji, or the unicode emoji character

---@alias discord.PollLayoutTypes
---| 1 # DEFAULT

---@class discord.PollMedia
---@field emoji? discord.PollEmoji The emoji of the field
---@field text? string The text of the field

---@class discord.PollMediaCreateRequest
---@field emoji? discord.PollEmojiCreateRequest The emoji of the field
---@field text? string The text of the field

---@class discord.PollMediaResponse
---@field emoji? discord.MessageReactionEmoji The emoji of the field
---@field text? string The text of the field

---@class discord.PollResults
---@field answer_counts discord.PollResultsEntry[] The counts for each answer
---@field is_finalized boolean Whether the votes have been precisely counted

---@class discord.PollResultsEntry
---@field count integer The number of votes for this answer
---@field id integer The answer_id
---@field me_voted boolean Whether the current user voted for this answer

---@alias discord.PremiumGuildTiers
---| 0 # NONE
---| 1 # TIER_1
---| 2 # TIER_2
---| 3 # TIER_3

---@class discord.PrivateChannel
---@field flags integer
---@field id discord.SnowflakeType
---@field last_message_id? discord.SnowflakeType
---@field last_pin_timestamp? string
---@field recipients discord.User[]
---@field type integer

---@class discord.PrivateGroupChannel
---@field application_id? discord.SnowflakeType
---@field flags integer
---@field icon? string
---@field id discord.SnowflakeType
---@field last_message_id? discord.SnowflakeType
---@field last_pin_timestamp? string
---@field managed? boolean
---@field name? string
---@field owner_id discord.SnowflakeType
---@field recipients discord.User[]
---@field type integer

---@class discord.PurchaseNotification
---@field guild_product_purchase? discord.GuildProductPurchase
---@field type discord.PurchaseType

---@alias discord.PurchaseType
---| 0 # GUILD_PRODUCT

---@class discord.ResolvedObjects
---@field channels? table<string, discord.GuildChannel|discord.PrivateChannel|discord.PrivateGroupChannel|discord.Thread>
---@field members? table<string, discord.BasicGuildMember>
---@field roles? table<string, discord.GuildRole>
---@field users? table<string, discord.User>

---@class discord.RichEmbed
---@field audio? discord.RichEmbedAudio
---@field author? discord.RichEmbedAuthor
---@field color? integer
---@field description? string
---@field fields? discord.RichEmbedField[]
---@field footer? discord.RichEmbedFooter
---@field image? discord.RichEmbedImage
---@field provider? discord.RichEmbedProvider
---@field thumbnail? discord.RichEmbedThumbnail
---@field timestamp? string
---@field title? string
---@field type? string
---@field url? string
---@field video? discord.RichEmbedVideo

---@class discord.RichEmbedAudio
---@field description? string
---@field url? string

---@class discord.RichEmbedAuthor
---@field icon_url? string
---@field name? string
---@field url? string

---@class discord.RichEmbedField
---@field inline? boolean
---@field name string
---@field value string

---@class discord.RichEmbedFooter
---@field icon_url? string
---@field text? string

---@class discord.RichEmbedImage
---@field description? string
---@field height? integer
---@field is_animated? boolean
---@field placeholder? string
---@field placeholder_version? integer
---@field url? string
---@field width? integer

---@class discord.RichEmbedProvider
---@field name? string
---@field url? string

---@class discord.RichEmbedThumbnail
---@field description? string
---@field height? integer
---@field is_animated? boolean
---@field placeholder? string
---@field placeholder_version? integer
---@field url? string
---@field width? integer

---@class discord.RichEmbedVideo
---@field description? string
---@field height? integer
---@field is_animated? boolean
---@field placeholder? string
---@field placeholder_version? integer
---@field url? string
---@field width? integer

---@class discord.RoleSelectComponent
---@field custom_id string
---@field default_values? discord.RoleSelectDefaultValueResponse[]
---@field disabled? boolean
---@field id integer
---@field max_values integer
---@field min_values integer
---@field placeholder? string
---@field type integer

---@class discord.RoleSelectComponentForMessageRequest
---@field custom_id string
---@field default_values? discord.RoleSelectDefaultValue[]
---@field disabled? boolean
---@field id? integer
---@field max_values? integer
---@field min_values? integer
---@field placeholder? string
---@field required? boolean
---@field type integer

---@class discord.RoleSelectDefaultValue
---@field id discord.SnowflakeType
---@field type string

---@class discord.RoleSelectDefaultValueResponse
---@field id discord.SnowflakeType
---@field type string

---@class discord.SectionComponent
---@field accessory discord.ButtonComponent|discord.ThumbnailComponent
---@field components discord.TextDisplayComponent[]
---@field id integer
---@field type integer

---@class discord.SectionComponentForMessageRequest
---@field accessory discord.ButtonComponentForMessageRequest|discord.ThumbnailComponentForMessageRequest
---@field components discord.TextDisplayComponentForMessageRequest[]
---@field id? integer
---@field type integer

---@class discord.SeparatorComponent
---@field divider boolean
---@field id integer
---@field spacing discord.MessageComponentSeparatorSpacingSize
---@field type integer

---@class discord.SeparatorComponentForMessageRequest
---@field divider? boolean
---@field id? integer
---@field spacing? discord.MessageComponentSeparatorSpacingSize
---@field type integer

---@alias discord.SnowflakeSelectDefaultValueTypes
---| "user" # USER
---| "role" # ROLE
---| "channel" # CHANNEL

---@alias discord.SnowflakeType astral.Snowflake

---@class discord.StandardSticker
---@field description? string
---@field format_type? discord.StickerFormatTypes
---@field id discord.SnowflakeType
---@field name string
---@field pack_id discord.SnowflakeType
---@field sort_value integer
---@field tags string
---@field type integer

---@alias discord.StickerFormatTypes
---| 1 # PNG
---| 2 # APNG
---| 3 # LOTTIE
---| 4 # GIF

---@alias discord.StickerTypes
---| 1 # STANDARD
---| 2 # GUILD

---@class discord.StringSelectComponent
---@field custom_id string
---@field disabled? boolean
---@field id integer
---@field max_values integer
---@field min_values integer
---@field options discord.StringSelectOption[]
---@field placeholder? string
---@field type integer

---@class discord.StringSelectComponentForMessageRequest
---@field custom_id string
---@field disabled? boolean
---@field id? integer
---@field max_values? integer
---@field min_values? integer
---@field options discord.StringSelectOptionForRequest[]
---@field placeholder? string
---@field required? boolean
---@field type integer

---@class discord.StringSelectOption
---@field default? boolean
---@field description? string
---@field emoji? discord.ComponentEmoji
---@field label string
---@field value string

---@class discord.StringSelectOptionForRequest
---@field default? boolean
---@field description? string
---@field emoji? discord.ComponentEmojiForRequest
---@field label string
---@field value string

---@class discord.TextDisplayComponent
---@field content string
---@field id integer
---@field type integer

---@class discord.TextDisplayComponentForMessageRequest
---@field content string
---@field id? integer
---@field type integer

---@class discord.TextInputComponent
---@field custom_id string
---@field id integer
---@field label? string
---@field max_length? integer
---@field min_length? integer
---@field placeholder? string
---@field required? boolean
---@field style discord.TextInputStyleTypes
---@field type integer
---@field value? string

---@alias discord.TextInputStyleTypes
---| 1 # SHORT
---| 2 # PARAGRAPH

---@class discord.Thread
---@field applied_tags? discord.SnowflakeType[]
---@field bitrate? integer
---@field flags integer
---@field guild_id discord.SnowflakeType
---@field id discord.SnowflakeType
---@field last_message_id? discord.SnowflakeType
---@field last_pin_timestamp? string
---@field member? discord.ThreadMember
---@field member_count integer
---@field message_count integer
---@field name string
---@field owner_id discord.SnowflakeType
---@field parent_id? discord.SnowflakeType
---@field permissions? string
---@field rate_limit_per_user? integer
---@field rtc_region? string
---@field thread_metadata discord.ThreadMetadata
---@field total_message_sent integer
---@field type integer
---@field user_limit? integer
---@field video_quality_mode? discord.VideoQualityModes

---@alias discord.ThreadAutoArchiveDuration
---| 60 # ONE_HOUR
---| 1440 # ONE_DAY
---| 4320 # THREE_DAY
---| 10080 # SEVEN_DAY

---@class discord.ThreadMember
---@field flags integer
---@field id discord.SnowflakeType
---@field join_timestamp string
---@field member? discord.GuildMember
---@field user_id discord.SnowflakeType

---@class discord.ThreadMetadata
---@field archive_timestamp? string
---@field archived boolean
---@field auto_archive_duration discord.ThreadAutoArchiveDuration
---@field create_timestamp? string
---@field invitable? boolean
---@field locked boolean

---@alias discord.ThreadSearchTagSetting
---| "match_all" # MATCH_ALL
---| "match_some" # MATCH_SOME

---@alias discord.ThreadSortOrder
---| 0 # LATEST_ACTIVITY
---| 1 # CREATION_DATE

---@class discord.ThumbnailComponent
---@field description? string
---@field id integer
---@field media discord.UnfurledMedia
---@field spoiler boolean
---@field type integer

---@class discord.ThumbnailComponentForMessageRequest
---@field description? string
---@field id? integer
---@field media discord.UnfurledMediaRequest
---@field spoiler? boolean
---@field type integer

---@alias discord.UInt32Type integer

---@class discord.UnfurledMedia
---@field attachment_id? discord.SnowflakeType
---@field content_scan_metadata? discord.ContentScanMetadata
---@field content_type? string
---@field flags? integer
---@field height? integer
---@field id discord.SnowflakeType
---@field placeholder? string
---@field placeholder_version? integer
---@field proxy_url? string
---@field url string
---@field width? integer

---@class discord.UnfurledMediaRequest
---@field url string

---@class discord.UnfurledMediaRequestWithAttachmentReferenceRequired
---@field url string

---@class discord.User
---@field accent_color? integer the user's banner color encoded as an integer representation of hexadecimal color code
---@field avatar? string the user's avatar hash
---@field avatar_decoration_data? discord.UserAvatarDecoration data for the user's avatar decoration
---@field banner? string the user's banner hash
---@field bot? boolean whether the user belongs to an OAuth2 application
---@field collectibles? discord.UserCollectibles data for the user's collectibles
---@field discriminator string the user's Discord-tag
---@field flags discord.Int53Type the flags on a user's account
---@field global_name? string the user's display name, if it is set
---@field id discord.SnowflakeType the user's id
---@field primary_guild? discord.UserPrimaryGuild the user's primary guild
---@field public_flags integer the public flags on a user's account
---@field system? boolean whether the user is an Official Discord System user (part of the urgent message system)
---@field username string the user's username, not unique across the platform

---@class discord.UserAvatarDecoration
---@field asset string the avatar decoration hash
---@field sku_id? discord.SnowflakeType id of the avatar decoration's SKU

---@class discord.UserCollectibles
---@field nameplate? discord.UserNameplate Object mapping of nameplate data

---@class discord.UserNameplate
---@field asset string Path to the nameplate asset
---@field label string The label of this nameplate. Currently unused
---@field palette discord.NameplatePalette Background color of the nameplate
---@field sku_id? discord.SnowflakeType ID of the nameplate SKU

---@alias discord.UserNotificationSettings
---| 0 # ALL_MESSAGES
---| 1 # ONLY_MENTIONS

---@class discord.UserPrimaryGuild
---@field badge? string the server tag badge hash
---@field identity_enabled? boolean whether the user is displaying the primary guild's server tag
---@field identity_guild_id? discord.SnowflakeType the id of the user's primary guild
---@field tag? string the text of the user's server tag, limited to 4 characters

---@class discord.UserSelectComponent
---@field custom_id string
---@field default_values? discord.UserSelectDefaultValueResponse[]
---@field disabled? boolean
---@field id integer
---@field max_values integer
---@field min_values integer
---@field placeholder? string
---@field type integer

---@class discord.UserSelectComponentForMessageRequest
---@field custom_id string
---@field default_values? discord.UserSelectDefaultValue[]
---@field disabled? boolean
---@field id? integer
---@field max_values? integer
---@field min_values? integer
---@field placeholder? string
---@field required? boolean
---@field type integer

---@class discord.UserSelectDefaultValue
---@field id discord.SnowflakeType
---@field type string

---@class discord.UserSelectDefaultValueResponse
---@field id discord.SnowflakeType
---@field type string

---@alias discord.VerificationLevels
---| 0 # NONE
---| 1 # LOW
---| 2 # MEDIUM
---| 3 # HIGH
---| 4 # VERY_HIGH

---@alias discord.VideoQualityModes
---| 1 # AUTO
---| 2 # FULL
