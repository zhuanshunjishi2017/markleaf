# Use the same release binary and assets as AppImage and Flatpak.
%global debug_package %{nil}
%global __os_install_post %{nil}
Name: markleaf
Version: %{ml_version}
Release: %{ml_release}
Summary: Visual Markdown editor
License: MIT
URL: https://github.com/zhuanshunjishi2017/markleaf
ExclusiveArch: x86_64 aarch64
Requires: gtk4 >= 4.14
Requires: libadwaita >= 1.5
Requires: poppler-utils

%description
MarkLeaf is a GTK Markdown editor with visual and source editing,
a document outline, and HTML, PDF and image export.

%install
mkdir -p "%{buildroot}"
cp -a "%{_topdir}/tree/usr" "%{buildroot}/"

%files
/usr/bin/markleaf
/usr/share/markleaf
/usr/share/applications/com.markleaf.MarkLeaf.desktop
/usr/share/metainfo/com.markleaf.MarkLeaf.metainfo.xml
/usr/share/mime/packages/com.markleaf.MarkLeaf.xml
/usr/share/icons/hicolor/*/apps/com.markleaf.MarkLeaf.*
/usr/share/icons/hicolor/256x256/mimetypes/com.markleaf.MarkLeaf-markdown.png
%license /usr/share/licenses/markleaf
