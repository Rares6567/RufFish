package flash.filesystem {
    import __ruffle__.stub_constructor;
    import __ruffle__.stub_getter;
    import __ruffle__.stub_method;

    import flash.net.FileReference;
    import flash.errors.IOError;
    import flash.utils.ByteArray;

    [API("661")]
    public class File extends FileReference {
        private static var _applicationDirectory:File = null;
        private static var _applicationStorageDirectory:File = null;
        private static var _documentsDirectory:File = null;
        private static var _userDirectory:File = null;
        private var _storagePath:String = null;

        public function File(path:String = null) {
            stub_constructor("flash.filesystem.File");
        }

        public static function get applicationDirectory():File {
            stub_getter("flash.filesystem.File", "applicationDirectory");

            if (_applicationDirectory === null) {
                _applicationDirectory = new File();
            }

            return _applicationDirectory;
        }

        public static function get applicationStorageDirectory():File {
            if (_applicationStorageDirectory === null) {
                _applicationStorageDirectory = storageFile("");
            }

            return _applicationStorageDirectory;
        }

        public static function get documentsDirectory():File {
            stub_getter("flash.filesystem.File", "documentsDirectory");

            if (_documentsDirectory === null) {
                _documentsDirectory = new File();
            }

            return _documentsDirectory;
        }

        public static function get userDirectory():File {
            stub_getter("flash.filesystem.File", "userDirectory");

            if (_userDirectory === null) {
                _userDirectory = new File();
            }

            return _userDirectory;
        }

        public static function get separator():String {
            stub_getter("flash.filesystem.File", "separator");

            return "/";
        }

        public function resolvePath(path:String):File {
            if (_storagePath != null) {
                if (path == null || path.charAt(0) == "/" || /[:\\\x00]/.test(path)) {
                    throw new ArgumentError("Expected an application-relative path.");
                }
                var components:Array = _storagePath == "" ? [] : _storagePath.split("/");
                for each (var part:String in path.split("/")) {
                    if (part == "..") {
                        if (components.length == 0) {
                            throw new ArgumentError("Path escapes application storage.");
                        }
                        components.pop();
                    } else if (part != "" && part != ".") {
                        components.push(part);
                    }
                }
                return storageFile(components.join("/"));
            }
            stub_method("flash.filesystem.File", "resolvePath");

            return new File();
        }

        public function get exists():Boolean {
            if (_storagePath != null) {
                return _storagePath == "" || storageSize(_storagePath) >= 0;
            }
            stub_getter("flash.filesystem.File", "exists");

            return false;
        }

        public function get nativePath():String {
            stub_getter("flash.filesystem.File", "nativePath");

            return "";
        }

        override public function get size():Number {
            if (_storagePath != null) {
                return _storagePath == "" ? 0 : Math.max(0, storageSize(_storagePath));
            }
            return super.size;
        }

        public function get url():String {
            if (_storagePath != null) {
                return "app-storage:/" + _storagePath;
            }
            stub_getter("flash.filesystem.File", "url");

            return "";
        }

        public function canonicalize():void {
            stub_method("flash.filesystem.File", "canonicalize");
        }

        public function createDirectory():void {
            stub_method("flash.filesystem.File", "createDirectory");
        }

        public function deleteDirectory(deleteDirectoryContents:Boolean = false):void {
            stub_method("flash.filesystem.File", "deleteDirectory");
        }

        public function getDirectoryListing():Array {
            stub_method("flash.filesystem.File", "getDirectoryListing");

            return [];
        }

        public function moveTo(newLocation:FileReference, overwrite:Boolean = false):void {
            if (_storagePath != null) {
                var destination:File = newLocation as File;
                if (!isStorageFile || destination == null || !destination.isStorageFile ||
                    !moveStorage(_storagePath, destination._storagePath, overwrite)) {
                    throw new IOError("Could not move the application storage file.");
                }
                return;
            }
            stub_method("flash.filesystem.File", "moveTo");
        }

        internal function get isStorageFile():Boolean {
            return _storagePath != null && _storagePath != "";
        }

        internal function readStorageFile():ByteArray {
            return readStorage(_storagePath);
        }

        internal function writeStorageFile(data:ByteArray):Boolean {
            return writeStorage(_storagePath, data);
        }

        private static function storageFile(path:String):File {
            var file:File = new File();
            file._storagePath = path;
            return file;
        }

        private static native function storageSize(path:String):Number;
        private static native function readStorage(path:String):ByteArray;
        private static native function writeStorage(path:String, data:ByteArray):Boolean;
        private static native function moveStorage(from:String, to:String, overwrite:Boolean):Boolean;
    }
}
