You are building an animation software using Rust that will take some images, combine them and create animations.
User will provide a TOML file that contains images, animation that needs to be applied to each image, and how long they stay visible.
Let's call this TOML file usrcfg, to not confuse this with application config.

There will be sections for images, let's call them image sections.
Each image section will contain image path, duration it stays visible, entry animation, and exit animation, and image effects. 
Each animation properties can be set in their own section under each image section, let's call them animation section.

The application do not need a gui, but implement it API first way, so that, later we can incorporate a gui.
Right now, focus on accepting a valid TOML file, and generate video from it. 

Use ffmpeg as needed, find a good animation generation crate, no need to write own, and incorporate all the animation with minimal customization options, that can be provided in usrcfg. The base config can be customized in application config, use well known crates whenever possible, instead of writing own.

Do not add too many cli options, everything should be done using usrcfg. But add an option that will automatically create a usrcfg file if user provides a path containing images

Log everything in a file, so that I can review later.
