%global debug_package %{nil}
%global _build_id_links none
%global __os_install_post %{nil}

Name:           lupaframe
Version:        %{lf_version}
Release:        1
Summary:        Work-in-progress desktop MRI viewer
License:        LicenseRef-LupaFrame-Education-1.0
URL:            https://github.com/bnelabs/LupaFrame
Source0:        %{lf_archive}
Requires:       glibc >= 2.39
Requires:       libgcc
Requires:       webkit2gtk4.1
Requires:       librsvg2
Requires:       xdg-utils

%description
Open MRI and 3D findings for bundled public practice cases.

%install
install -d %{buildroot}/usr/lib/lupaframe
tar -xzf %{SOURCE0} --strip-components=1 -C %{buildroot}/usr/lib/lupaframe
mv %{buildroot}/usr/lib/lupaframe/share %{buildroot}/usr/share
mv %{buildroot}/usr/lib/lupaframe/bin %{buildroot}/usr/bin

%files
/usr/bin/lupaframe
/usr/lib/lupaframe
/usr/share/applications/lupaframe.desktop
/usr/share/icons/hicolor/scalable/apps/lupaframe.svg
%doc /usr/share/doc/lupaframe
%license /usr/share/licenses/lupaframe
