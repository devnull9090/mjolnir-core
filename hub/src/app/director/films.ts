// Only the camera transform and horizontal FOV travel with each frame.
// Unreal world centimetres, then degrees in FlyCam's console order.
export type Pose = [x: number, y: number, z: number, pitch: number, yaw: number, roll: number, fov: number];

export type Mark = {
  frame: number;
  label: string;
  subject: string;
  title: string;
  note: string;
  wide: Pose;
  portrait: Pose;
};

export type Film = {
  id: string;
  label: string;
  navLabel: string;
  title: string;
  guide: string;
  sheet: string;
  frames: number;
  youtube?: { wide: string; short: string };
  tiktok?: string;
  map: "Blood Gulch" | "Snow Gulch";
  stageOrigin?: [x: number, y: number, z: number];
  inspiration?: { creator: string; profile: string; clip: string };
  openingFrame: number;
  marks: Mark[];
};

export const films: Film[] = [
  {
    id: "part-1",
    map: "Blood Gulch",
    tiktok: "https://www.tiktok.com/@devnull9090/video/7723115453995961614",
    label: "Grass Detail / Part 01",
    navLabel: "01 · Magnum",
    title: "Blood Gulch got a little too clear",
    guide: "/docs/guides/director-grass-detail",
    sheet: "grass-detail-1.csv",
    frames: 894,
    youtube: {
      wide: "https://www.youtube.com/watch?v=ogXF4wltZYQ",
      short: "https://www.youtube.com/shorts/xdLozzoRXbU",
    },
    openingFrame: 360,
    marks: [
      {
        frame: 105,
        label: "Setup",
        subject: "The teal spotter turns toward Mac",
        title: "Who’s asking?",
        note: "The wide shot keeps both Spartans in the conversation. The phone camera moves in on the teal spotter. Mac gets the whole frame when he answers.",
        wide: [12885.84, 25308.97, 667.75, 2.46, -114.61, 0, 43.34],
        portrait: [12830.88, 25208.81, 684.91, 0.13, -127.53, 0, 22.12],
      },
      {
        frame: 360,
        label: "Flash",
        subject: "The Magnum flash lights Mac’s blue armor",
        title: "Cut on the flash",
        note: "The Magnum fires exactly 12 seconds in. The wide camera looks along Mac’s arms. For the Short we swing around to see his stance and leave room for the muzzle flash.",
        wide: [12778.96, 25124.5, 699.85, -5.19, -55.85, -2.3, 58],
        portrait: [12819.97, 25162.75, 710.85, -7.9, -87.27, -2.3, 38],
      },
      {
        frame: 382,
        label: "Brass",
        subject: "A spent case spins above the pistol",
        title: "Follow the empty case",
        note: "Focus leaves the muzzle for the spinning brass. Both cameras use the same position here. Changing just the field of view keeps the case large against Mac’s blurred armor.",
        wide: [12786.3, 25047.42, 702.02, -11.65, -15.02, -0.41, 40],
        portrait: [12786.3, 25047.42, 702.02, -11.65, -15.02, -0.41, 29],
      },
      {
        frame: 465,
        label: "Flight",
        subject: "The copper bullet passes over the canyon floor",
        title: "Ride beside the bullet",
        note: "The camera moves with the copper prop. The canyon sliding past sells the speed. Pulling the portrait camera a few centimetres farther back keeps both ends in view.",
        wide: [19807.74, 40043.55, 675.68, -1.84, -10.7, 16.29, 43.25],
        portrait: [19805.52, 40044.1, 675.76, -1.86, -13.12, 11.73, 32.22],
      },
      {
        frame: 514,
        label: "Focus",
        subject: "Orange comes into focus beyond the blurred bullet",
        title: "Let the audience guess",
        note: "Slip behind the bullet and pull focus to Orange. The soft copper shape at the bottom points the eye toward the wrong target just before the cut.",
        wide: [24568.67, 50234.34, 181.32, 0.94, 62.66, -0.21, 32.63],
        portrait: [24566.79, 50231.4, 181.61, 0.89, 62.58, -0.15, 24.31],
      },
      {
        frame: 536,
        label: "Snip",
        subject: "The tip of a grass blade falls beside an orange boot",
        title: "One blade of grass",
        note: "Eight frames after contact, the tip is still falling. Keep the boot in the background for scale. A tiny snip does more for the joke here than a second gunshot.",
        wide: [25321.19, 51937.28, 66.53, -4.81, -7.89, 0, 70],
        portrait: [25321.19, 51937.28, 66.53, -4.81, -7.89, 0, 33],
      },
    ],
  },
  {
    id: "part-2",
    map: "Blood Gulch",
    tiktok: "https://www.tiktok.com/@devnull9090/video/7723116129798950157",
    label: "Grass Detail / Part 02",
    navLabel: "02 · Warthog",
    title: "A little to the left",
    guide: "/docs/guides/director-warthog",
    sheet: "grass-detail-2.csv",
    frames: 894,
    youtube: {
      wide: "https://www.youtube.com/watch?v=OXJNW1hJDBo",
      short: "https://www.youtube.com/shorts/_ODmaxj7AFY",
    },
    openingFrame: 251,
    marks: [
      {
        frame: 138,
        label: "Hands",
        subject: "The spotter measures a small gap with two open gloves",
        title: "Show the distance",
        note: "The spotter brings both open gloves together, then moves them left as a pair. Keep the gap against the bright chest plate so the tiny request reads even on a phone.",
        wide: [12851.18, 25194.43, 686.71, 1.43, -135.52, -0.33, 36.03],
        portrait: [12851.18, 25194.43, 686.71, 1.43, -135.52, -0.33, 18.56],
      },
      {
        frame: 191,
        label: "Spin",
        subject: "The rear tire spins against the grass",
        title: "Cut from hands to horsepower",
        note: "Match the size of the gloves to a spinning Warthog wheel. We dropped the portrait camera about 44 cm so the tire fills the width and the fender still fits above it.",
        wide: [26046.83, 52318.77, 184.69, -13.12, -0.61, -2.1, 59],
        portrait: [26057.38, 52327.7, 140.8, 4.44, -3.26, -2.1, 42],
      },
      {
        frame: 251,
        label: "Jump",
        subject: "Orange launches the Warthog off a ridge",
        title: "Leave the ridge in frame",
        note: "Six frames into the jump, the Warthog has cleared the rock. Backing up for the vertical shot leaves a strip of daylight under the tires and shows how far there is to fall.",
        wide: [20711.79, 50835.95, 1531.9, -1.22, 130.19, -3.67, 53.14],
        portrait: [20875.38, 50671.97, 1536.9, -1.23, 131.05, -3.7, 38.96],
      },
      {
        frame: 281,
        label: "Orbit",
        subject: "The underside of the airborne Warthog against the sky",
        title: "Take the camera underneath",
        note: "Time slows near the top of the arc. We widen the lens and roll the camera under the chassis. The wheels against the blue sky tell you which way the vehicle is facing.",
        wide: [21075.36, 51955.52, 771.75, 61.89, -55.66, 146.07, 98.81],
        portrait: [21038.89, 52001.25, 665.01, 61.79, -54.9, 146.76, 60.87],
      },
      {
        frame: 311,
        label: "Impact",
        subject: "Dust rises as the front tires hit the ground",
        title: "Land in two beats",
        note: "The front wheels touched down one frame ago. The rear pair still has two frames to go. Two suspension hits and a short camera shake give the landing its weight.",
        wide: [23733.5, 52611.82, 312.46, -0.05, -133.46, 1.72, 49],
        portrait: [23733.5, 52611.82, 312.46, -0.05, -133.46, 1.72, 43],
      },
      {
        frame: 796,
        label: "Release",
        subject: "The clipped blade springs upright under the tire",
        title: "Move exactly one inch",
        note: "Orange backs up 2.54 cm. Focus follows the end of the grass as it springs free of the tread. Hold on the cut edge long enough to hear the little pip.",
        wide: [25312.03, 51883.85, 65.35, -5.62, 46.04, 0.4, 40],
        portrait: [25312.03, 51883.85, 65.35, -5.62, 46.04, 0.4, 32],
      },
    ],
  },
  {
    id: "overlook",
    map: "Blood Gulch",
    tiktok: "https://www.tiktok.com/@devnull9090/video/7723117147790036238",
    label: "Overlook / Prop study",
    navLabel: "Overlook",
    title: "Blood Gulch Lager",
    guide: "/docs/guides/director-overlook",
    sheet: "overlook.csv",
    frames: 392,
    youtube: {
      wide: "https://www.youtube.com/watch?v=lqVq5vxoajU",
      short: "https://www.youtube.com/shorts/ZIY5R_ZKxuI",
    },
    inspiration: {
      creator: "@gamingnostaIgia",
      profile: "https://x.com/gamingnostaIgia",
      clip: "https://x.com/gamingnostaIgia/status/2135424533247017284/video/1",
    },
    openingFrame: 51,
    marks: [
      {
        frame: 9,
        label: "Label",
        subject: "Red holds a green MJOLNIR Core can in front of the visor",
        title: "Start on the lettering",
        note: "Both lenses start in the same place. A narrower horizontal field of view keeps the lettering legible in portrait. Leave room above the lid for the glove.",
        wide: [8336.61, 29844.02, 2200.17, -4.44, 176.21, -2.27, 50.58],
        portrait: [8336.61, 29844.02, 2200.17, -4.44, 176.21, -2.27, 26.38],
      },
      {
        frame: 38,
        label: "Tab",
        subject: "A gloved fingertip catches the pull tab on the sealed lid",
        title: "Find the edge of the tab",
        note: "Rise above the rim as the finger arrives. We placed the fingertip first and solved back to the wrist and elbow so the glove stays in contact as the lever moves.",
        wide: [8309.2, 29829.6, 2218.31, -36.38, 118.45, -0.58, 49.74],
        portrait: [8309.2, 29829.6, 2218.31, -36.38, 118.45, -0.58, 25.54],
      },
      {
        frame: 51,
        label: "Pop",
        subject: "Droplets rise above the open can as Red lifts the silver tab",
        title: "Let the snap lead the spray",
        note: "The seal breaks at frame 43. Eight frames later, the tab is still rising while the scored panel folds into the can. The camera keeps circling as the droplets slow down.",
        wide: [8303, 29830.44, 2219.05, -40.36, 100.66, 1.07, 49.7],
        portrait: [8303, 29830.44, 2219.05, -40.36, 100.66, 1.07, 25.5],
      },
      {
        frame: 90,
        label: "Reveal",
        subject: "A Warthog sits on the canyon road beyond two softly focused Spartans",
        title: "Cut from the rim to the road",
        note: "The hiss carries across the only cut. Focus starts on the parked Warthog and moves back to the helmets. The portrait camera starts 53 cm higher to fit the ring above the pair.",
        wide: [8040.49, 29569.35, 2327, -16.7, 37.8, 0, 81],
        portrait: [8080, 29600, 2380, -17.25, 37.8, 0, 46],
      },
      {
        frame: 215,
        label: "Sip",
        subject: "Red tips the can against a gold visor while Blue looks across Blood Gulch",
        title: "Keep the rim on the visor",
        note: "The rim meets the helmet at frame 184. From there the helmet drives the can and the elbow follows. A tiny metal tap sells the contact. The gulp sells the impossible part.",
        wide: [8056.42, 29581.71, 2314.24, -16.7, 37.8, 0, 81],
        portrait: [8106.54, 29620.59, 2358.41, -17.25, 37.8, 0, 46],
      },
      {
        frame: 391,
        label: "Settle",
        subject: "The can drops back beside Red’s raised knee as the two Spartans face the valley",
        title: "Watch the ledge move",
        note: "Compare the weapons at the bottom of Reveal and Settle. The portrait camera travels 98 cm forward and 64 cm down. Its lens stays at 46° as the foreground moves past the frame.",
        wide: [8087.17, 29605.56, 2289.59, -16.7, 37.8, 0, 81],
        portrait: [8157.79, 29660.34, 2315.76, -17.25, 37.8, 0, 46],
      },
    ],
  },
  {
    id: "christmas",
    map: "Blood Gulch",
    tiktok: "https://www.tiktok.com/@devnull9090/video/7723117746443062541",
    label: "Grass Detail / Christmas",
    navLabel: "Christmas",
    title: "A Blood Gulch Christmas",
    guide: "/docs/guides/director-christmas",
    sheet: "christmas.csv",
    frames: 1965,
    youtube: {
      wide: "https://www.youtube.com/watch?v=d55r35qE1kQ",
      short: "https://www.youtube.com/shorts/wjy_6mbzCuY",
    },
    openingFrame: 56,
    marks: [
      {
        frame: 56,
        label: "Blade",
        subject: "An Elite in a Santa hat raises an energy sword over Christmas dinner",
        title: "Give the carver ten frames",
        note: "The grip fills the screen first. Cut out at frame 51 and back in at 61. For the Short, lift the camera 15 cm and tip down so the hat, blade and ham all fit.",
        wide: [12815.17, 24647.71, 690.7, -1.81, 156.11, -0.15, 74.5],
        portrait: [12815.89, 24670.54, 705.7, -5.63, 159.93, -0.15, 57.5],
      },
      {
        frame: 103,
        label: "Flight",
        subject: "A slice of ham sails past Mac’s red scarf",
        title: "Follow the slice",
        note: "Both cameras travel with the ham. Keep the slice sharp against the soft scarf and narrow the portrait view by 12°. Let the plate clatter four frames before we see it.",
        wide: [12649.69, 24658.37, 672.16, -7.29, 46.5, -0.57, 35.41],
        portrait: [12649.69, 24658.37, 672.16, -7.29, 46.5, -0.57, 23.41],
      },
      {
        frame: 471,
        label: "Table",
        subject: "The guests sit around a rooftop dinner table beside the Christmas tree",
        title: "Show who’s at dinner",
        note: "The wide shot spreads the guests across the roof. Back the portrait camera away and raise it 61 cm. Now you can read the places on both sides of the table.",
        wide: [12579.75, 24354.52, 723.57, -8.85, 78.36, 0, 88.73],
        portrait: [12519, 24269.2, 784.57, -14.34, 73.07, 0, 52.87],
      },
      {
        frame: 641,
        label: "Radio",
        subject: "The Elite holds a hand to his earpiece under a Santa hat",
        title: "Let the voice give it away",
        note: "Match the low angle in both views. The hand at the earpiece and the sound of the reply tell Mac who his guest is. Wait until frame 663 to see Mac catch on.",
        wide: [12703.27, 24717.59, 680.3, 23.36, 128.11, 0, 51.25],
        portrait: [12703.27, 24717.59, 680.3, 23.36, 128.11, 0, 30.9],
      },
      {
        frame: 1073,
        label: "Card",
        subject: "A handwritten RADIO GUY place card sits between two guests",
        title: "Give the card a beat",
        note: "Look down at the table for 64 frames. The tap just before the cut draws the eye to the card. The smaller portrait field of view keeps the handwriting readable.",
        wide: [12606.46, 24707.1, 643.9, -27.21, 53.62, 0, 55.35],
        portrait: [12606.46, 24707.1, 643.9, -27.21, 53.62, 0, 35.35],
      },
      {
        frame: 1691,
        label: "Guests",
        subject: "A crowd of Covenant in party hats cheers on the snowy ridge",
        title: "How many others?",
        note: "Mac says yes before we see the guest list. Raise the portrait camera over three metres to see the rows behind the front line. Give the cheer a full 70 frames before cutting back.",
        wide: [13358.06, 26980.26, 602.71, -3.17, 67.69, 0, 58],
        portrait: [13525.41, 27339.16, 929.2, -17.2, 68.47, 0, 46],
      },
    ],
  },
  {
    id: "landing",
    map: "Snow Gulch",
    tiktok: "https://www.tiktok.com/@devnull9090/video/7723714499563310350",
    label: "Grass Detail / The delivery",
    navLabel: "Landing",
    title: "Cleared for Landing",
    guide: "/docs/guides/director-landing",
    sheet: "landing.csv",
    frames: 1800,
    youtube: {
      wide: "https://www.youtube.com/watch?v=Vx3TtzjOfno",
      short: "https://www.youtube.com/shorts/xT1h8jVWwzk",
    },
    openingFrame: 158,
    marks: [
      {
        frame: 120,
        label: "Flyover",
        subject: "A Pelican with a red nose and lights flies above the canyon",
        title: "Look up on the pilot’s reply",
        note: "The wide pass shows the lights along the wing. Swing the portrait view toward the nose and give the pilot’s answer a moment before the engines take over.",
        wide: [23157.81, 48179.95, 513.37, 21.64, -3.58, -3.2, 60.69],
        portrait: [23750.32, 45869.65, 329.2, 25.7, 33.97, -3.26, 43],
      },
      {
        frame: 158,
        label: "Patch",
        subject: "The Pelican descends beside a freshly cleared rectangle of snow",
        title: "Keep the mistake in view",
        note: "Show the clear patch and where the pilot actually lands in the same shot. The Short looks down from five metres higher, stacking the ship above Mac’s hard work.",
        wide: [19798.48, 45447.4, 1991.18, -16.24, 19.29, -0.24, 55.06],
        portrait: [20414.11, 48113.69, 2493.85, -26.44, -12.97, -0.24, 46.06],
      },
      {
        frame: 196,
        label: "Gear",
        subject: "The landing gear presses into fresh snow and throws up powder",
        title: "Make the ship feel heavy",
        note: "Drop to the height of the foot and hold the horizon just off level. Give the gear time to press into the snow after the thud at 189. Save the whiteout for frame 212.",
        wide: [25601.98, 47207.39, 234.76, -3.7, 172.93, -1.21, 35.67],
        portrait: [25601.98, 47207.39, 234.76, -3.7, 172.93, -1.21, 25.23],
      },
      {
        frame: 290,
        label: "Wash",
        subject: "Snow sticks to Mac’s blue armor as he leans on his shovel",
        title: "Leave some snow behind",
        note: "Hold this shot for three seconds. The snow on the armor connects it to the whiteout. The Short opens up enough below the visor to keep the shovel in the joke.",
        wide: [24532.91, 48173.11, 315.2, -0.54, -162.92, 0.45, 41.27],
        portrait: [24532.91, 48173.11, 315.2, -0.54, -162.92, 0.45, 27.27],
      },
      {
        frame: 475,
        label: "Ramp",
        subject: "Two Marines stand in the open cargo bay in front of stacked cases",
        title: "Wait for the doors",
        note: "Keep the center of the ramp fixed in both views. Let the doorway frame the Marines, then hold long enough to count the cases before Mac asks if this is the small package.",
        wide: [25644.97, 47230.28, 378.57, 5.04, -111.67, 0.52, 42.51],
        portrait: [25644.97, 47230.28, 378.57, 5.04, -111.67, 0.52, 32.56],
      },
      {
        frame: 1291,
        label: "Path",
        subject: "A shoveled path curves past the Warthog from the cases to Red Base",
        title: "Turn the path up the screen",
        note: "Follow the curve across the wide frame. Move around the Warthog and change yaw by almost 78° for portrait. The eye now travels from the cases at the bottom to the entrance at the top.",
        wide: [26568.85, 46596.65, 1704.95, -40.92, -15.93, -1.24, 61.77],
        portrait: [27327.87, 44842.67, 1524.24, -40.84, 61.71, -1.24, 43.81],
      },
    ],
  },
  {
    id: "chef",
    map: "Snow Gulch",
    stageOrigin: [30200, 43900, 27700],
    tiktok: "https://www.tiktok.com/@devnull9090/video/7724413401660689694",
    label: "Grass Detail / The galley",
    navLabel: "Yes, Chef!",
    title: "Yes, Chef!",
    guide: "/docs/guides/director-chef",
    sheet: "chef.csv",
    frames: 900,
    youtube: {
      wide: "https://www.youtube.com/watch?v=-Rhv5pDtpZY",
      short: "https://www.youtube.com/shorts/fM8h8OlF__M",
    },
    openingFrame: 540,
    marks: [
      {
        frame: 76,
        label: "Alarm",
        subject: "Two Grunts in white chef hats throw up their hands in the galley",
        title: "Leave room for the pan",
        note: "Keep the cooks on opposite sides of the board. Look above their hats in portrait. The extra headroom catches the saucepan before the cut to the underside at frame 92.",
        wide: [30410.22, 43896, 27859.88, -3.81, -180, 1.78, 52.13],
        portrait: [30410.22, 43896, 27859.88, -3.81, -180, 1.78, 49.62],
      },
      {
        frame: 391,
        label: "Pan",
        subject: "A Grunt wears a copper saucepan over a white chef hat",
        title: "Keep the accident in shot",
        note: "Hold the pan on the hat through the complaint about the crispy potato. The wide frame includes the chef’s chest. In portrait the handle still clears the top of the hat.",
        wide: [30319.51, 43876, 27866, -1.15, -161.52, 0, 52.92],
        portrait: [30319.51, 43876, 27866, -2.22, -162.37, 0.13, 44.61],
      },
      {
        frame: 495,
        label: "Badge",
        subject: "The RADIO GUY place card is pinned to the chef’s white coat",
        title: "Bring back a familiar prop",
        note: "Hold the badge for 33 frames after the chef says Mac saved him a seat. Both cameras share the same slight roll. Recognize the handwriting from Christmas dinner?",
        wide: [30239.03, 43834, 27858, 1.35, 153.65, 2.1, 23.91],
        portrait: [30239.03, 43834, 27858, 1.35, 153.65, 2.1, 18.26],
      },
      {
        frame: 540,
        label: "Counter",
        subject: "The Elite chef stands between two Grunts behind a dish of potatoes",
        title: "Set up the throw",
        note: "Keep the dish below the chef and a cook on each side. For portrait, aim a little farther left and narrow the lens. You still need to see who has the butter and where it has to go.",
        wide: [30469.67, 43932, 27874, 1.04, -173.92, 0, 58.26],
        portrait: [30469.67, 43932, 27874, 1.04, -175.3, 0, 44.1],
      },
      {
        frame: 651,
        label: "Butter",
        subject: "A pat of butter turns in midair with the chef blurred behind it",
        title: "Let the butter take over",
        note: "Start following the butter on frame 625. Ease the focus toward the chef as the butter turns. Cut back out at 672 so there’s time to see him duck.",
        wide: [30222.06, 43951.54, 27908.97, -2.34, -167.34, 1.44, 36.1],
        portrait: [30222.06, 43951.54, 27908.97, -2.35, -167.58, 1.44, 26.25],
      },
      {
        frame: 736,
        label: "Landing",
        subject: "The butter lands on a single golden potato in the steaming dish",
        title: "Land on the right potato",
        note: "Look down at the hot potato from just above the dish. Keep the camera on the landing spot for contact at 727. Wait another 28 frames before you show the Grunt’s reaction.",
        wide: [30244, 43877, 27838.64, -20.34, 167.8, 0, 35.05],
        portrait: [30244, 43877, 27838.64, -20.34, 167.8, 0, 22.04],
      },
    ],
  },
  {
    id: "everybody-in",
    map: "Snow Gulch",
    tiktok: "https://www.tiktok.com/@devnull9090/video/7725273679684193550",
    label: "Grass Detail / New Year’s Eve",
    navLabel: "New Year",
    title: "Everybody In · A Blood Gulch New Year",
    guide: "/docs/guides/director-everybody-in",
    sheet: "everybody-in.csv",
    frames: 1800,
    youtube: {
      wide: "https://www.youtube.com/watch?v=q2eTpA9yy3c",
      short: "https://www.youtube.com/shorts/e5y_kDKAlAM",
    },
    openingFrame: 1490,
    marks: [
      {
        frame: 50,
        label: "Radar",
        subject: "A tablet on the table shows 300 contacts outside Red Base",
        title: "Give the number a frame",
        note: "Tilt down nearly 56° for 39 frames. The tablet fills the wide view. In portrait you see enough table to place it beside the guests. Hold the crowd back until frame 194.",
        wide: [28962.73, 48205.75, 673.77, -55.95, -96.97, -0.43, 51.4],
        portrait: [28962.73, 48205.75, 673.77, -55.95, -96.97, -0.43, 49.43],
      },
      {
        frame: 227,
        label: "Crowd",
        subject: "A crowd of Covenant follows the Elite through the snow under the aurora",
        title: "Answer with a crowd",
        note: "Give Orange one short answer, then show the size of the invitation. In portrait, use the glow above the ridge to separate the rows. Move closer on the next cut to find the potatoes.",
        wide: [25166.91, 44777.34, 223.84, 9.07, -112.99, -1.11, 88.07],
        portrait: [25127.93, 44795.52, 223.84, 7.32, -111.96, -1.11, 54.52],
      },
      {
        frame: 755,
        label: "Lift",
        subject: "Mac carries Cortana’s glowing projector above its empty dock",
        title: "Pick up the missing guest",
        note: "Keep the projector level as it moves onto Mac’s palm. The wide shot pairs his visor with Cortana. The Short leaves room below her feet to show the dock they’ve just left.",
        wide: [28783.3, 48208.99, 707.77, -8.94, -38.1, -0.6, 55.76],
        portrait: [28783.3, 48208.99, 707.77, -8.94, -38.1, -0.6, 35.56],
      },
      {
        frame: 1255,
        label: "Fuses",
        subject: "A bright spark divides along multiple lines in the snow leading to the fireworks",
        title: "Show where the sparks go",
        note: "Bank both cameras almost 18° as the spark divides. Keep the junction and the cases in the same view. By the time the count reaches five, the next shot is already beside the racks.",
        wide: [27479.33, 44578.72, 908.73, -50.48, -150.95, 17.71, 96.71],
        portrait: [27479.33, 44578.72, 908.73, -50.48, -150.95, 17.71, 70.49],
      },
      {
        frame: 1490,
        label: "Midnight",
        subject: "The group celebrates beneath fireworks and the gold digits of 2027",
        title: "Make room for the year",
        note: "Compare the gold digits. In the wide shot they flank the burst. In portrait they sit together above it. The taller camera looks up another four degrees to keep the group in view.",
        wide: [29003.7, 48682.14, 605.57, 10.91, -113.75, 0.23, 71.5],
        portrait: [28967.91, 48583.31, 625.22, 15.08, -114.79, -0.11, 54.85],
      },
      {
        frame: 1760,
        label: "Print",
        subject: "A signed photograph shows the party gathered under the fireworks",
        title: "Take the picture twice",
        note: "The click comes in close on the friends. The print uses a separate group camera for the same moment. Leave it up for three seconds so the last joke can play over the photo.",
        wide: [29013.71, 48622.13, 607.2, 8.27, -115.65, 0, 63],
        portrait: [28965.09, 48567.57, 633.2, 13.42, -114.89, 0, 55.25],
      },
    ],
  },
];

export function cameraCommands([x, y, z, pitch, yaw, roll, fov]: Pose) {
  return [
    `mjolnir_camera pos ${x} ${y} ${z}`,
    `mjolnir_camera rot ${pitch} ${yaw} ${roll}`,
    `mjolnir_camera fov ${fov}`,
  ];
}

// Move all angles together when a film used a separate set above the map.
export function moveSet(pose: Pose, from: NonNullable<Film["stageOrigin"]>, to: string[]): Pose | null {
  const result: Pose = [...pose];
  for (let axis = 0; axis < 3; axis++) {
    const value = to[axis]?.trim();
    if (!value || !Number.isFinite(Number(value))) return null;
    result[axis] = Number((pose[axis] - from[axis] + Number(value)).toFixed(2));
  }
  return result;
}
