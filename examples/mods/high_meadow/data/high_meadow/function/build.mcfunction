# Only build in the observatory. Leave existing blocks in place.
# The entire ring fits in the chunk where the visit function lands.
execute if dimension high_meadow:observatory run fill 12 65 6 12 65 10 waxed_cut_copper keep
execute if dimension high_meadow:observatory run fill 12 73 6 12 73 10 waxed_cut_copper keep
execute if dimension high_meadow:observatory run fill 12 67 4 12 71 4 waxed_oxidized_cut_copper keep
execute if dimension high_meadow:observatory run fill 12 67 12 12 71 12 waxed_oxidized_cut_copper keep
execute if dimension high_meadow:observatory run setblock 12 72 5 sea_lantern keep
execute if dimension high_meadow:observatory run setblock 12 72 11 sea_lantern keep
execute if dimension high_meadow:observatory run setblock 12 66 5 sea_lantern keep
execute if dimension high_meadow:observatory run setblock 12 66 11 sea_lantern keep
# Three buttresses and a pair of lamps marking the sightline.
execute if dimension high_meadow:observatory run fill 11 64 4 13 65 4 dark_prismarine keep
execute if dimension high_meadow:observatory run fill 11 64 12 13 65 12 dark_prismarine keep
execute if dimension high_meadow:observatory run fill 11 64 7 13 64 9 dark_prismarine keep
execute if dimension high_meadow:observatory run fill 11 66 4 13 66 4 waxed_cut_copper keep
execute if dimension high_meadow:observatory run fill 11 66 12 13 66 12 waxed_cut_copper keep
execute if dimension high_meadow:observatory run fill 7 64 5 7 65 5 chiseled_quartz_block keep
execute if dimension high_meadow:observatory run fill 7 64 11 7 65 11 chiseled_quartz_block keep
execute if dimension high_meadow:observatory run setblock 7 66 5 ochre_froglight keep
execute if dimension high_meadow:observatory run setblock 7 66 11 ochre_froglight keep
