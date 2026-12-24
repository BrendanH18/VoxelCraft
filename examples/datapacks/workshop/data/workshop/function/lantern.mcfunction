# Run in the blue workshop after its floor appears. Keep existing blocks.
# A quartz post, a warm lantern and a cap of two copper colours.
execute if dimension workshop:rooms/blue_floor run fill 5 64 3 5 64 5 dark_prismarine keep
execute if dimension workshop:rooms/blue_floor run fill 4 64 4 6 64 4 dark_prismarine keep
execute if dimension workshop:rooms/blue_floor run fill 5 65 4 5 66 4 quartz_pillar keep
execute if dimension workshop:rooms/blue_floor run setblock 5 67 4 ochre_froglight keep
execute if dimension workshop:rooms/blue_floor run fill 5 68 3 5 68 5 waxed_oxidized_cut_copper keep
execute if dimension workshop:rooms/blue_floor run fill 4 68 4 6 68 4 waxed_oxidized_cut_copper keep
execute if dimension workshop:rooms/blue_floor run setblock 5 69 4 waxed_cut_copper keep
# A void protects a block in the copy. Ordinary air clears the other.
execute if dimension workshop:rooms/blue_floor run setblock 4 64 3 structure_void keep
execute if dimension workshop:rooms/blue_floor run setblock 4 64 10 diamond_block keep
execute if dimension workshop:rooms/blue_floor run setblock 6 64 12 gold_block keep
# Use each editor in turn. Load starts with no size, so the first press
# shows the preview and a second press places the copy.
execute if dimension workshop:rooms/blue_floor run setblock 3 64 2 structure_block[mode=save]{mode:"SAVE",name:"workshop:lantern",posX:1,posY:0,posZ:1,sizeX:3,sizeY:6,sizeZ:3} keep
execute if dimension workshop:rooms/blue_floor run setblock 3 64 9 structure_block[mode=load]{mode:"LOAD",name:"workshop:lantern",posX:1,posY:0,posZ:1} keep
