import customtkinter as ctk
import json
import os
from PIL import Image, ImageTk
import sys
def save_player_name(name):
    os.makedirs('saves', exist_ok=True)
    with open('saves/player.json', 'w') as f:
        json.dump({"name": name}, f)

def load_player_name():
    try:
        with open('saves/player.json', 'r') as f:
            data = json.load(f)
            return data.get("name")
    except (FileNotFoundError, json.JSONDecodeError):
        return None

class ModernMenu:
    def __init__(self):
        self.choice = 0
        
        # Set theme and color scheme
        ctk.set_appearance_mode("dark")
        ctk.set_default_color_theme("blue")
        
        # Create main window
        self.root = ctk.CTk()
        self.root.title("Visual Novel")
        self.root.geometry("1280x720")
        
        # Create main container
        self.main_frame = ctk.CTkFrame(self.root, fg_color="transparent")
        self.main_frame.pack(expand=True, fill="both", padx=40, pady=40)
        
        # Title
        self.title_label = ctk.CTkLabel(
            self.main_frame,
            text="Visual Novel",
            font=ctk.CTkFont(family="Roboto", size=64, weight="bold")
        )
        self.title_label.pack(pady=(0, 20))
        
        # Welcome message
        self.welcome_label = ctk.CTkLabel(
            self.main_frame,
            text="Welcome, Adventurer!",
            font=ctk.CTkFont(family="Roboto", size=24)
        )
        self.welcome_label.pack(pady=(0, 40))
        
        # Button container
        self.button_frame = ctk.CTkFrame(self.main_frame, fg_color="transparent")
        self.button_frame.pack(expand=True)
        
        # Buttons
        button_width = 300
        button_height = 50
        
        self.start_button = ctk.CTkButton(
            self.button_frame,
            text="Start Your Adventure",
            command=self.start_game,
            width=button_width,
            height=button_height,
            font=ctk.CTkFont(size=18),
            corner_radius=25
        )
        self.start_button.pack(pady=10)
        
        self.change_name_button = ctk.CTkButton(
            self.button_frame,
            text="Change Identity",
            command=self.ask_player_name,
            width=button_width,
            height=button_height,
            font=ctk.CTkFont(size=18),
            corner_radius=25
        )
        self.change_name_button.pack(pady=10)
        
        self.quit_button = ctk.CTkButton(
            self.button_frame,
            text="Exit",
            command=self.quit_game,
            width=button_width,
            height=button_height,
            font=ctk.CTkFont(size=18),
            corner_radius=25,
            fg_color="#D35B58",
            hover_color="#C83632"
        )
        self.quit_button.pack(pady=10)
        
        # Center window on screen
        self.center_window(self.root)
        
        # Update welcome message
        self.update_welcome_message()
        
        # Show name dialog if first time
        if not load_player_name():
            self.root.after(100, self.ask_player_name)

    def center_window(self, window):
        window.update_idletasks()
        width = window.winfo_width()
        height = window.winfo_height()
        x = (window.winfo_screenwidth() // 2) - (width // 2)
        y = (window.winfo_screenheight() // 2) - (height // 2)
        window.geometry(f'+{x}+{y}')

    def update_welcome_message(self):
        name = load_player_name()
        if name:
            self.welcome_label.configure(text=f"Welcome, {name}!")
        else:
            self.welcome_label.configure(text="Welcome, Adventurer!")

    def ask_player_name(self):
        dialog = ctk.CTkToplevel(self.root)
        dialog.title("Your Identity")
        dialog.geometry("500x300")
        dialog.transient(self.root)
        dialog.grab_set()
        
        # Center dialog
        self.center_window(dialog)
        
        # Dialog content
        label = ctk.CTkLabel(
            dialog,
            text="What is your name?",
            font=ctk.CTkFont(size=20)
        )
        label.pack(pady=(40, 20))
        
        entry = ctk.CTkEntry(
            dialog,
            width=300,
            height=40,
            font=ctk.CTkFont(size=16),
            placeholder_text="Enter your name..."
        )
        entry.pack(pady=20)
        entry.focus()
        
        def submit():
            name = entry.get().strip()
            if name:
                save_player_name(name)
                self.update_welcome_message()
                dialog.destroy()
        
        submit_button = ctk.CTkButton(
            dialog,
            text="Continue",
            command=submit,
            width=200,
            height=40,
            font=ctk.CTkFont(size=16),
            corner_radius=20
        )
        submit_button.pack(pady=20)
        
        entry.bind('<Return>', lambda e: submit())

    def start_game(self):
        self.choice = 1
        self.root.destroy()

    def quit_game(self):
        self.choice = 0
        self.root.destroy()

    def run(self):
        try:
            self.root.mainloop()
        except:
            pass
        return self.choice

def show_menu():
    menu = ModernMenu()
    choice = menu.run()
    return choice

if __name__ == "__main__":
    choice = show_menu()
    sys.stdout.write(str(choice))