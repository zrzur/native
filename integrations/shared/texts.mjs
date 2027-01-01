// Every text of both plugins, in the seven languages of Zrzur.
// After a change: node shared/generate.mjs
export const LANGUAGES = ['en', 'ar', 'de', 'fr', 'es', 'ru', 'zh-Hans'];

const all = (en, ar, de, fr, es, ru, zh) => ({ en, ar, de, fr, es, ru, 'zh-Hans': zh });

export const TEXTS = {
  description: all(
    'Mute, deafen, camera, screen share and leave for your call in Zrzur.',
    'كتم الميكروفون والسماعة والكاميرا ومشاركة الشاشة ومغادرة مكالمتك في Zrzur.',
    'Stummschalten, Ton aus, Kamera, Bildschirm teilen und Verlassen für deinen Anruf in Zrzur.',
    "Micro, son, caméra, partage d'écran et fin de ton appel dans Zrzur.",
    'Micrófono, audio, cámara, pantalla compartida y salida de tu llamada en Zrzur.',
    'Микрофон, звук, камера, демонстрация экрана и выход из звонка в Zrzur.',
    '在 Zrzur 通话中控制静音、拒听、摄像头、屏幕共享和离开。',
  ),

  // actions
  mute: all('Mute', 'كتم', 'Stummschalten', 'Micro muet', 'Silenciar', 'Заглушить', '静音'),
  deafen: all('Deafen', 'كتم السماعة', 'Ton aus', 'Mettre en sourdine', 'Ensordecerse', 'Отключить звук', '拒听'),
  camera: all('Camera', 'الكاميرا', 'Kamera', 'Caméra', 'Cámara', 'Камера', '摄像头'),
  share: all('Share screen', 'مشاركة الشاشة', 'Bildschirm teilen', "Partager l'écran", 'Compartir pantalla', 'Демонстрация экрана', '共享屏幕'),
  leave: all('Leave call', 'مغادرة المكالمة', 'Anruf verlassen', "Quitter l'appel", 'Salir de la llamada', 'Покинуть звонок', '离开通话'),
  show: all('Show Zrzur', 'إظهار Zrzur', 'Zrzur zeigen', 'Afficher Zrzur', 'Mostrar Zrzur', 'Показать Zrzur', '显示 Zrzur'),

  // what each does
  muteTip: all(
    'Mute your microphone, or push to talk',
    'اكتم ميكروفونك، أو استخدم «اضغط للتحدث»',
    'Dein Mikrofon stummschalten oder Push-to-Talk',
    'Coupe ton micro, ou appuie pour parler',
    'Silencia tu micrófono o pulsa para hablar',
    'Заглушить микрофон или говорить по нажатию',
    '关闭麦克风，或按键说话',
  ),
  deafenTip: all(
    'Hear nobody, and mute your microphone',
    'لا تسمع أحدًا، ويُكتم ميكروفونك',
    'Niemanden hören und das Mikrofon stummschalten',
    "N'entends plus personne et coupe ton micro",
    'No oyes a nadie y tu micrófono se silencia',
    'Никого не слышать и заглушить микрофон',
    '听不到任何人，并关闭麦克风',
  ),
  cameraTip: all(
    'Turn your camera on or off in a call',
    'شغّل الكاميرا أو أوقفها أثناء المكالمة',
    'Deine Kamera im Anruf ein- oder ausschalten',
    'Active ou coupe ta caméra pendant un appel',
    'Enciende o apaga tu cámara en una llamada',
    'Включить или выключить камеру в звонке',
    '在通话中打开或关闭摄像头',
  ),
  shareTip: all(
    'Choose in Zrzur what to share, or stop the share',
    'اختر في Zrzur ما تشاركه، أو أوقف المشاركة',
    'In Zrzur wählen, was du teilst, oder das Teilen beenden',
    'Choisis dans Zrzur quoi partager, ou arrête le partage',
    'Elige en Zrzur qué compartir o deja de compartir',
    'Выбрать в Zrzur, что показать, или остановить демонстрацию',
    '在 Zrzur 中选择要共享的内容，或停止共享',
  ),
  leaveTip: all(
    'Leave the call you are in',
    'غادر المكالمة التي أنت فيها',
    'Den laufenden Anruf verlassen',
    "Quitte l'appel en cours",
    'Sal de la llamada en la que estás',
    'Покинуть текущий звонок',
    '离开当前通话',
  ),
  showTip: all(
    'Bring the Zrzur window forward',
    'أظهر نافذة Zrzur في المقدمة',
    'Das Zrzur-Fenster nach vorne holen',
    'Affiche la fenêtre de Zrzur au premier plan',
    'Trae la ventana de Zrzur al frente',
    'Вывести окно Zrzur на передний план',
    '将 Zrzur 窗口置于前台',
  ),

  // the two states of an action, chosen in a multi action
  muteOff: all('Unmute', 'إلغاء الكتم', 'Stummschaltung aufheben', 'Réactiver le micro', 'Activar micrófono', 'Включить микрофон', '取消静音'),
  deafenOff: all('Undeafen', 'إلغاء كتم السماعة', 'Ton an', 'Activer le son', 'Activar audio', 'Включить звук', '取消拒听'),
  cameraOff: all('Camera off', 'إيقاف الكاميرا', 'Kamera aus', 'Caméra coupée', 'Cámara apagada', 'Камера выключена', '关闭摄像头'),
  cameraOn: all('Camera on', 'تشغيل الكاميرا', 'Kamera an', 'Caméra activée', 'Cámara encendida', 'Камера включена', '打开摄像头'),
  shareOff: all('Stop sharing', 'إيقاف المشاركة', 'Teilen beenden', 'Arrêter le partage', 'Dejar de compartir', 'Остановить демонстрацию', '停止共享'),

  // on a key that is not connected, two short lines
  keyOff: all('Zrzur:\nSettings', 'Zrzur:\nالإعدادات', 'Zrzur:\nEinstellungen', 'Zrzur :\nParamètres', 'Zrzur:\nAjustes', 'Zrzur:\nНастройки', 'Zrzur:\n设置'),
  keyAsking: all('Allow in\nZrzur', 'اسمح في\nZrzur', 'In Zrzur\nerlauben', 'Autorise\ndans Zrzur', 'Permite en\nZrzur', 'Разреши\nв Zrzur', '在 Zrzur\n中允许'),
  keyRefused: all('Press to\nconnect', 'اضغط\nللاتصال', 'Drücken:\nverbinden', 'Appuie pour\nte connecter', 'Pulsa para\nconectar', 'Нажми для\nсвязи', '按下\n连接'),

  // the settings panel
  connection: all('Connection', 'الاتصال', 'Verbindung', 'Connexion', 'Conexión', 'Соединение', '连接状态'),
  ready: all('Connected to Zrzur', 'متصل بـ Zrzur', 'Mit Zrzur verbunden', 'Connecté à Zrzur', 'Conectado a Zrzur', 'Подключено к Zrzur', '已连接到 Zrzur'),
  off: all('Not connected', 'غير متصل', 'Nicht verbunden', 'Non connecté', 'Sin conexión', 'Нет соединения', '未连接'),
  asking: all(
    'Zrzur is asking you now. Choose Allow there.',
    'يسألك Zrzur الآن. اختر «سماح» هناك.',
    'Zrzur fragt dich gerade. Wähle dort „Erlauben“.',
    'Zrzur te pose la question. Choisis « Autoriser ».',
    'Zrzur te pregunta ahora. Elige «Permitir» allí.',
    'Zrzur сейчас спрашивает. Выбери там «Разрешить».',
    'Zrzur 正在询问你。请在那里选择“允许”。',
  ),
  refused: all(
    'Zrzur did not allow it. Connect to be asked again.',
    'لم يسمح Zrzur بذلك. اضغط «اتصال» ليسألك مجددًا.',
    'Zrzur hat es nicht erlaubt. Verbinde dich, um erneut gefragt zu werden.',
    "Zrzur ne l'a pas autorisé. Connecte-toi pour qu'il demande à nouveau.",
    'Zrzur no lo permitió. Conecta para que te pregunte otra vez.',
    'Zrzur не дал доступ. Подключись, чтобы он спросил снова.',
    'Zrzur 未允许。请点击“连接”再次询问。',
  ),
  where: all(
    'Open Zrzur and switch it on in Settings, Keyboard shortcuts, Stream Deck and other controllers.',
    'افتح Zrzur وفعّله من الإعدادات، ثم اختصارات لوحة المفاتيح، ثم Stream Deck وأجهزة التحكم الأخرى.',
    'Öffne Zrzur und schalte es ein: Einstellungen, Tastenkürzel, Stream Deck und andere Steuergeräte.',
    "Ouvre Zrzur et active l'option dans Paramètres, Raccourcis clavier, Stream Deck et autres contrôleurs.",
    'Abre Zrzur y actívalo en Ajustes, Atajos de teclado, Stream Deck y otros controladores.',
    'Открой Zrzur и включи: Настройки, Горячие клавиши, Stream Deck и другие пульты.',
    '打开 Zrzur，在“设置”、“键盘快捷键”、“Stream Deck 和其他控制器”中开启。',
  ),
  connect: all('Connect', 'اتصال', 'Verbinden', 'Se connecter', 'Conectar', 'Подключиться', '连接'),
  mode: all('When pressed', 'عند الضغط', 'Beim Drücken', "À l'appui", 'Al pulsar', 'При нажатии', '按下时'),
  modeToggle: all('Mute or unmute', 'كتم أو إلغاء الكتم', 'Stumm ein oder aus', 'Couper ou réactiver', 'Silenciar o activar', 'Заглушить или включить', '静音或取消静音'),
  modeOn: all('Only mute', 'الكتم فقط', 'Nur stummschalten', 'Couper seulement', 'Solo silenciar', 'Только заглушить', '仅静音'),
  modeOff: all('Only unmute', 'إلغاء الكتم فقط', 'Nur Stummschaltung aufheben', 'Réactiver seulement', 'Solo activar', 'Только включить', '仅取消静音'),
  modeTalk: all('Push to talk', 'اضغط للتحدث', 'Push-to-Talk', 'Appuyer pour parler', 'Pulsar para hablar', 'Говорить по нажатию', '按键说话'),
  language: all('Language', 'اللغة', 'Sprache', 'Langue', 'Idioma', 'Язык', '语言'),
  languageSame: all('Same as Stream Deck', 'مثل Stream Deck', 'Wie Stream Deck', 'Comme Stream Deck', 'Igual que Stream Deck', 'Как в Stream Deck', '与 Stream Deck 相同'),
};

/** All texts of one language */
export const inLanguage = (language) => Object.fromEntries(Object.entries(TEXTS).map(([id, t]) => [id, t[language]]));
